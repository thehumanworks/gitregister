------------------------------- MODULE Skills -------------------------------
\* ARCHITECTURE §5.9 "Agent skills", D114, REQ-SKILL-001/002, M5-12.
\* One invocation addresses one name and target. Project all activity onto that
\* destination. Two commands suffice for the check-to-link race. They carry
\* equal or different bundles. A third party can take the name at any point.
\* "A" and "B" stand for whole distinct bytes. "other" is a user's file,
\* "unsafe" a link or special file. A bad base, discovery error, worktree or
\* unsafe directory gives a "blocked" request. Tests check actual path and byte
\* comparisons, command syntax, permissions and the distinct catalog entries.
\*
\* Stable ancestors, private staging names once opened, atomic no-replace link.
\* Model creation by others, not later edits of occupied names. The answer is
\* about what was linked or seen at comparison. Any later edit is a fresh start.
\* Missing directories are one bit. Partial creation is indistinguishable from
\* an incomplete path on retry. A crash can leave a private file or directories,
\* never a part of the guide at its final name. A stale sibling on retry is a
\* "taken" candidate or unrelated. No power loss, blocked I/O, stdout faults,
\* real bytes, elapsed time or proof of the code in this bounded check.
\*
\* Mutations checked with Skills.cfg (trace length in states):
\*   Misspell the directory creation state        TypeOK                  3
\*   Load the other version from disk             SelectionIsLocal        3
\*   Create a directory before validation         OnlySafeInstallsWrite   2
\*   Replace a winner by rename                   NoReplacement           9
\*   Reuse a taken staging name                   NoReplacement           6
\*   Publish a partial write                      PublishedWhole          8
\*   Accept any existing file                     HonestResult            4
\*   Stage again despite a match                  HonestResult            4
\*   Refuse an absent destination                 HonestResult            3
\*   Refuse a lost race without rechecking        HonestResult           10
\*   Omit scheduling fairness                     CommandsEnd             6 (stutter)
EXTENDS TLC

Workers == {1, 2}
Bundles == {"A", "B"}
Requests == Bundles \cup {"invalid", "blocked", "list", "loadA", "loadB"}
Answers == Bundles \cup {"list", "refused", "created", "same", "stopped"}
Running == {"select", "compare", "mkdir", "open", "write", "sync", "link", "won", "lost", "recheck"}

VARIABLES request, pc, dir, file, temp
disk == <<dir, file, temp>>
vars == <<request, pc, disk>>

Init ==
  /\ request \in [Workers -> Requests]
  /\ pc = [i \in Workers |-> "select"]
  /\ dir = FALSE /\ file = "free"
  /\ temp = [i \in Workers |-> "free"]

To(i, step) == pc' = [pc EXCEPT ![i] = step]
Put(i, value) == temp' = [temp EXCEPT ![i] = value]

\* Steps 1 and 2. Only a validated install can reach the filesystem protocol.
Select(i) ==
  /\ pc[i] = "select"
  /\ To(i, CASE request[i] \in Bundles -> "compare"
             [] request[i] = "list" -> "list"
             [] request[i] = "loadA" -> "A"
             [] request[i] = "loadB" -> "B"
             [] OTHER -> "refused")
  /\ UNCHANGED disk

\* Step 3. Only a missing file on the initial look can lead to a write.
Compare(i) ==
  /\ pc[i] \in {"compare", "recheck"}
  /\ To(i, IF file = "free" /\ pc[i] = "compare" THEN "mkdir"
           ELSE IF file = request[i] THEN "same" ELSE "refused")
  /\ UNCHANGED disk

\* Step 4. Make missing directories, then open a fresh sibling exclusively.
MakeDirs(i) ==
  /\ pc[i] = "mkdir" /\ To(i, "open") /\ dir' = TRUE
  /\ UNCHANGED <<file, temp>>

Open(i) ==
  /\ pc[i] = "open"
  /\ IF temp[i] = "free" THEN To(i, "write") /\ Put(i, "part")
     ELSE To(i, "refused") /\ UNCHANGED temp
  /\ UNCHANGED <<dir, file>>

\* A kill during write leaves "part". The complete bytes still need sync.
Write(i) ==
  /\ pc[i] = "write" /\ To(i, "sync") /\ Put(i, request[i])
  /\ UNCHANGED <<dir, file>>
Sync(i) ==
  /\ pc[i] = "sync" /\ To(i, "link") /\ UNCHANGED disk

\* The link itself decides who won. Remove just our sibling, best effort.
Publish(i) ==
  /\ pc[i] = "link"
  /\ IF file = "free" THEN To(i, "won") /\ file' = temp[i]
     ELSE To(i, "lost") /\ UNCHANGED file
  /\ UNCHANGED <<dir, temp>>

Clean(i) ==
  /\ pc[i] \in {"won", "lost"}
  /\ To(i, IF pc[i] = "won" THEN "created" ELSE "recheck")
  /\ (Put(i, "free") \/ UNCHANGED temp)
  /\ UNCHANGED <<dir, file>>

\* Step 5. A failure or kill at any boundary, including after publication.
\* A failed write can also clean up its own sibling before returning.
Stop(i) ==
  /\ pc[i] \in Running /\ To(i, "stopped")
  /\ (UNCHANGED temp \/ (pc[i] \in {"write", "sync", "link"} /\ Put(i, "free")))
  /\ UNCHANGED <<dir, file>>

\* Prior entry or intervening creator. A sibling collision must not reuse or
\* remove an existing file. No new entry is needed once all commands ended.
Other ==
  /\ dir' = TRUE /\ UNCHANGED pc
  /\ \/ file = "free" /\ file' \in Bundles \cup {"other", "unsafe"} /\ UNCHANGED temp
     \/ \E i \in Workers : temp[i] = "free" /\ pc[i] \in {"select", "compare", "mkdir", "open"}
                          /\ Put(i, "taken") /\ UNCHANGED file

Step(i) == Select(i) \/ Compare(i) \/ MakeDirs(i) \/ Open(i) \/ Write(i) \/ Sync(i)
           \/ Publish(i) \/ Clean(i)
Done == \A i \in Workers : pc[i] \in Answers
Next == /\ UNCHANGED request
        /\ IF Done THEN UNCHANGED vars ELSE Other \/ \E i \in Workers : Step(i) \/ Stop(i)

\* Every command still at work is scheduled and its I/O returns (§5.9 step 5).
\* No fairness on Stop. A kill cannot be required for a command to terminate.
Spec == Init /\ [][Next]_vars /\ (\A i \in Workers : WF_vars(Step(i) /\ UNCHANGED request))

-----------------------------------------------------------------------------
TypeOK ==
  /\ request \in [Workers -> Requests] /\ pc \in [Workers -> Running \cup Answers]
  /\ dir \in BOOLEAN /\ file \in Bundles \cup {"free", "other", "unsafe", "part"}
  /\ temp \in [Workers -> Bundles \cup {"free", "taken", "part"}]

\* Read commands answer from the binary. Invalid requests never start an install.
SelectionIsLocal ==
  \A i \in Workers : request[i] \notin Bundles /\ pc[i] \notin {"select", "stopped"} =>
     \/ request[i] = "list" /\ pc[i] = "list"
     \/ request[i] = "loadA" /\ pc[i] = "A"
     \/ request[i] = "loadB" /\ pc[i] = "B"
     \/ request[i] \in {"invalid", "blocked"} /\ pc[i] = "refused"

OnlySafeInstallsWrite ==
  [][\A i \in Workers : pc'[i] # pc[i] /\ request[i] \notin Bundles => UNCHANGED disk]_vars

NoReplacement ==
  [][ /\ file # "free" => UNCHANGED file
      /\ \A i \in Workers : pc[i] = "link" /\ pc'[i] = "won" => file = "free"
      /\ \A i \in Workers : temp[i] = "taken" => temp'[i] = "taken" ]_vars

PublishedWhole ==
  [][pc' # pc /\ file' # file =>
       \E i \in Workers : pc[i] = "link" /\ pc'[i] = "won" /\ dir /\ file' = request[i] ]_vars

\* A refusal of a valid install needs an actual obstacle. Together with
\* CommandsEnd, a run without failures or obstacles must succeed. A matching
\* file needs no writes, even after losing a race.
HonestResult ==
  [][\A i \in Workers : request[i] \in Bundles /\ pc'[i] # pc[i] /\ pc'[i] # "stopped" =>
        /\ pc'[i] = "refused" =>
             \/ pc[i] = "open" /\ temp[i] = "taken"
             \/ pc[i] \in {"compare", "recheck"} /\ file \notin {"free", request[i]}
        /\ pc'[i] \notin Bundles \cup {"list"}
        /\ pc'[i] = "created" => pc[i] = "won" /\ file = request[i]
        /\ pc'[i] = "same" => pc[i] \in {"compare", "recheck"} /\ file = request[i]
        /\ pc[i] \in {"compare", "recheck"} /\ file # "free" =>
             pc'[i] = (IF file = request[i] THEN "same" ELSE "refused") /\ UNCHANGED disk ]_vars

CommandsEnd == <>Done
=============================================================================
