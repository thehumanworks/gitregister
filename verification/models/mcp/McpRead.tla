------------------------------- MODULE McpRead -------------------------------
\* MCP admission and release (ARCHITECTURE §5.13, D113, REQ-MCP-001 to 003).
\*
\* One serial dispatcher, any number of independent messages on either binding. McpQueue models
\* stdio scheduling, cancellation, IDs and progress. This model asks what may reach the repository
\* and then the writer, even when nothing reaches the client. No state is written to the register.
\*
\* Inputs are equivalence classes. "refused" includes HTTP origin, path, bearer and mirror failures.
\* "bad" includes framing, JSON, metadata, version, method and argument failures. "limited" is the
\* 21st call in a second. Either decision is possible at every call, independent of earlier calls.
\* Counting time, framing bytes, testing each reason and bounding output belong to the code tests.
\* "off" is an attempted transcript call without launch consent. Each run can only be on or off,
\* but allowing either here on successive calls also checks that consent is never inherited.
\*
\* Follow any one session before pagination. "held" represents sync's effective decision, including
\* ancestors. "unknown" includes failed reads and incomplete or newer ledgers. Heads a and b have
\* different shown snapshots. "continue" names a, including a supplied snapshot at offset zero.
\* A missing snapshot at a nonzero offset is "bad". "unusable" has no usable matching local
\* transcript. The manifest check and local read are one observation of the selected immutable object.
\* "error" stands for no data about this session, including a listing which omits the session.
\*
\* Recheck may observe any combination of changes by another process, including read failures.
\* Only these observations matter. A change reversed between observations or made after them need
\* not be seen. The model does not assume an atomic snapshot of the ledger and sharing marks.
\*
\* Mutation on a scratch copy                     Violated promise             Trace (states)
\* invalid initial input                          TypeOK                       1
\* skip HTTP admission                            OnlyAdmittedCallsRead        4
\* execute a rate-limited call                    OnlyAdmittedCallsRead        4
\* ignore effective privacy                       OnlyEligibleData             6
\* accept a stale continuation                    OnlyEligibleData             6
\* release despite changed or unreadable marks    RecheckBeforeRelease         7
\* send an RPC error on a notification            NoReplyForNotifications      4
EXTENDS Naturals

Calls == {"metadata", "first", "continue"}
Inputs == Calls \cup {"refused", "bad", "limited", "off", "static", "notice"}
Heads == {"a", "b", "unusable", "purged", "scrubbed", "unknown"}
Marks == {"open", "held"}
Data == {"summary", "text"}

VARIABLES phase, input, head, mark, opened, check, answer
vars == <<phase, input, head, mark, opened, check, answer>>

\* No register data or permission outlives a single request.
Init ==
  /\ phase = "ready" /\ input = "none" /\ answer = "none"
  /\ head = "none" /\ mark = "none" /\ opened = FALSE /\ check = {}

\* Receive. A whole HTTP request or stdio frame, including a rejected frame.
Receive ==
  /\ phase = "ready" /\ input' \in Inputs /\ phase' = "admit"
  /\ UNCHANGED <<head, mark, opened, check, answer>>

\* Admit. A refusal cannot be routed to a tool.
Admit ==
  /\ phase = "admit"
  /\ phase' = IF input = "refused" THEN "release" ELSE "classify"
  /\ UNCHANGED <<input, head, mark, opened, check, answer>>

\* Classify. A notification, discovery, tools/list, a protocol error or a rate refusal ends here.
\* An otherwise valid tool call with bad HTTP admission remains a call if the gate is skipped.
CallBody == input \in Calls \/ input = "refused"
Classify ==
  /\ phase = "classify"
  /\ phase' = IF CallBody THEN "read" ELSE "release"
  /\ answer' = CASE CallBody \/ input = "notice" -> "none"
                  [] input = "static" -> "static"
                  [] OTHER -> "error"
  /\ UNCHANGED <<input, head, mark, opened, check>>

\* Read. Each invocation opens the register anew. In particular there is no cache for continuations.
Read ==
  /\ phase = "read" /\ phase' = "select"
  /\ head' \in Heads /\ mark' \in Marks
  /\ UNCHANGED <<input, opened, check, answer>>

\* Read. Apply visibility to listings and direct IDs. A continuation must still name the shown snapshot.
Select ==
  /\ phase = "select"
  /\ LET eligible == mark = "open" /\ head \notin {"unknown", "purged", "scrubbed"}
         show == eligible /\ (input # "continue" \/ head = "a")
     IN /\ opened' = (show /\ input # "metadata")
        /\ answer' = CASE ~show -> "error"
                        [] input = "metadata" -> "summary"
                        [] head = "unusable" -> "error"
                        [] OTHER -> "text"
        /\ phase' = IF answer' \in Data THEN "recheck" ELSE "release"
  /\ UNCHANGED <<input, head, mark, check>>

\* Recheck and release. Each bit means that one independent observation succeeded and agreed.
Checks == {"store", "head", "marks"}
Recheck ==
  /\ phase = "recheck" /\ phase' = "release"
  /\ check' \in SUBSET Checks
  /\ answer' = IF check' = Checks THEN answer ELSE "error"
  /\ UNCHANGED <<input, head, mark, opened>>

\* Releasing a reply, dropping it after a disconnect and suppression on cancellation all forget it.
\* For a notification "none" allows an empty HTTP acknowledgement but no RPC body.
Forget ==
  /\ phase = "release" /\ phase' = "ready" /\ input' = "none" /\ answer' = "none"
  /\ head' = "none" /\ mark' = "none" /\ opened' = FALSE /\ check' = {}

Next == Receive \/ Admit \/ Classify \/ Read \/ Select \/ Recheck \/ Forget
Spec == Init /\ [][Next]_vars

TypeOK ==
  /\ phase \in {"ready", "admit", "classify", "read", "select", "recheck", "release"}
  /\ input \in Inputs \cup {"none"} /\ answer \in Data \cup {"none", "static", "error"}
  /\ head \in Heads \cup {"none"} /\ mark \in Marks \cup {"none"}
  /\ opened \in BOOLEAN /\ check \subseteq Checks

OnlyAdmittedCallsRead ==
  (phase = "read" \/ head # "none") => input \in Calls

OnlyEligibleData ==
  /\ (opened \/ answer \in Data) => (head \in {"a", "b", "unusable"} /\ mark = "open")
  /\ opened => (input = "first" \/ (input = "continue" /\ head = "a"))
  /\ answer = "text" => (opened /\ head \in {"a", "b"})
  /\ answer = "summary" => input = "metadata"

RecheckBeforeRelease ==
  /\ (phase = "release" /\ answer \in Data) => check = {"store", "head", "marks"}
  /\ phase = "ready" => (answer = "none" /\ head = "none" /\ mark = "none" /\ check = {})

NoReplyForNotifications ==
  (input = "notice" /\ phase = "release") => answer = "none"
=============================================================================
