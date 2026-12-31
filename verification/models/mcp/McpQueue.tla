------------------------------ MODULE McpQueue ------------------------------
\* Stdio worker and reader (ARCHITECTURE §5.13 Receive, Queue and cancel, D113, REQ-MCP-003).
\*
\* Frames bounds the ordinary requests. A fresh ordinal is the identity of a token, independent
\* of the wire ID in ids. Three requests suffice for a running call, its duplicate and a reuse.
\* Two IDs distinguish matching from unrelated cancellation. Two waiting places instead of eight
\* exercise FIFO order, a full queue and cancellation of a later call. Read-ahead before a blocked
\* enqueue is outside the queue. Such an enqueue cannot observe a cancellation behind it. All
\* interleavings where a cancellation is observed before or after admission are explored.
\*
\* Each frame here would execute if admitted. McpRead separately checks which frames need a read
\* and which have no reply. Only cancellation notifications alter this queue. Invalid cancellations
\* are stuttering steps. No assumptions on how quickly the client writes or closes stdin.
\* The worker's own synchronous work and output eventually return (possibly with an error).
\* Model output as one attempt after claiming, including a partial write followed by failure.
\* Abrupt process exit at any state leaves no durable queue and cannot produce another reply.
\*
\* Mutation on a scratch copy                 Violated promise       Trace (states)
\* invalid initial reply ID                   TypeOK                  1
\* enqueue when full                          BoundedInOrder          4
\* always reply with ID 1                     OneReplyPerFrame        4
\* accept a duplicate pending ID              OneReplyPerFrame        3
\* cancel every live token                    CancellationIsLocal     3
\* work on a cancelled queued frame           CancellationIsLocal     4
\* claim despite cancellation during work     CancellationIsLocal     5
\* drop weak fairness of the worker           EveryFrameEnds          7 then stutter
EXTENDS Naturals, Sequences

CONSTANTS Frames, Capacity
Numbers == 1..Frames
IDs == {1, 2}

VARIABLES
  ids,        \* wire ID by request ordinal
  queue,      \* ordinals waiting
  duplicate,  \* request ordinals refused on arrival (no live token)
  cancelled,  \* requests whose live token received cancellation
  phase,      \* idle, working, claimed, failed
  active,     \* worker's request ordinal, zero when idle
  reply,      \* ID to send, zero for no ID
  eof,        \* no more input
  done,       \* model only: how many frames have ended
  sent,       \* model only: which replies the worker wrote
  requested,  \* model only: arrivals matched by a cancellation before their reply was claimed
  skipped     \* model only: a cancelled request did not start work

vars == <<ids, queue, duplicate, cancelled, phase, active, reply, eof, done, sent, requested, skipped>>

Init ==
  /\ ids = <<>> /\ queue = <<>> /\ duplicate = {} /\ cancelled = {}
  /\ phase = "idle" /\ active = 0 /\ reply = 0 /\ eof = FALSE
  /\ done = 0 /\ sent = {} /\ requested = {} /\ skipped = TRUE

Waiting == {queue[i] : i \in DOMAIN queue}
Live == (Waiting \cup (IF phase = "working" THEN {active} ELSE {})) \ duplicate

\* Queue. Snapshot the duplicate decision while the ID is still pending. Backpressure at capacity.
Enqueue(id) ==
  /\ ~eof /\ phase # "failed" /\ Len(ids) < Frames /\ Len(queue) < Capacity
  /\ ids' = Append(ids, id) /\ queue' = Append(queue, Len(ids) + 1)
  /\ duplicate' = IF \E i \in Live : ids[i] = id
                   THEN duplicate \cup {Len(ids) + 1} ELSE duplicate
  /\ UNCHANGED <<cancelled, phase, active, reply, eof, done, sent, requested, skipped>>

\* Cancel. A token is live from admission through skip or claim. Late and unrelated IDs do nothing.
Cancel(id) ==
  /\ ~eof /\ phase # "failed"
  /\ cancelled' = cancelled \cup {i \in Live : ids[i] = id}
  \* Count from the history, independently of queue membership and token lookup.
  /\ requested' = requested \cup {i \in DOMAIN ids :
       i > done /\ i \notin duplicate /\ ids[i] = id /\ ~(i = active /\ phase = "claimed")}
  /\ UNCHANGED <<ids, queue, duplicate, phase, active, reply, eof, done, sent, skipped>>

\* Receive. Discard an unterminated tail. A closed input does not abandon accepted work.
EndInput ==
  /\ ~eof /\ phase # "failed" /\ eof' = TRUE
  /\ UNCHANGED <<ids, queue, duplicate, cancelled, phase, active, reply, done, sent, requested, skipped>>

\* Queue. Dequeue and check before any work. Duplicate errors never execute a call and have no ID.
Start ==
  /\ phase = "idle" /\ queue # <<>>
  /\ LET i == Head(queue)
     IN /\ queue' = Tail(queue)
        /\ IF i \in cancelled
           THEN /\ done' = done + 1 /\ UNCHANGED <<phase, active>>
           ELSE /\ active' = i /\ phase' = IF i \in duplicate THEN "claimed" ELSE "working"
                /\ UNCHANGED done
        /\ skipped' = (i \in requested => phase' = "idle")
  /\ UNCHANGED <<ids, duplicate, cancelled, reply, eof, sent, requested>>

\* Queue and cancel. A synchronous read may finish. Claiming its token races only with Cancel.
Claim ==
  /\ phase = "working"
  /\ IF active \in cancelled
     THEN /\ phase' = "idle" /\ active' = 0 /\ done' = done + 1 /\ reply' = 0
     ELSE /\ phase' = "claimed" /\ reply' = ids[active] /\ UNCHANGED <<active, done>>
  /\ UNCHANGED <<ids, queue, duplicate, cancelled, eof, sent, requested, skipped>>

\* Receive. One writer. A failed write terminates without waiting for another byte of input.
Write ==
  /\ phase = "claimed"
  /\ \/ /\ phase' = "idle" /\ done' = done + 1 /\ sent' = sent \cup {active}
        /\ UNCHANGED queue
     \/ /\ phase' = "failed" /\ done' = Len(ids) /\ queue' = <<>>
        /\ UNCHANGED sent
  /\ active' = 0 /\ reply' = 0
  /\ UNCHANGED <<ids, duplicate, cancelled, eof, requested, skipped>>

Finished ==
  /\ (phase = "failed" \/ (eof /\ phase = "idle" /\ queue = <<>>))
  /\ UNCHANGED vars

Worker == Start \/ Claim \/ Write
Next == Worker \/ EndInput \/ (\E id \in IDs : Enqueue(id) \/ Cancel(id)) \/ Finished
Spec == Init /\ [][Next]_vars /\ WF_vars(Worker)

TypeOK ==
  /\ ids \in Seq(IDs) /\ Len(ids) <= Frames /\ queue \in Seq(Numbers)
  /\ duplicate \subseteq DOMAIN ids /\ cancelled \subseteq DOMAIN ids
  /\ phase \in {"idle", "working", "claimed", "failed"}
  /\ active \in 0..Len(ids) /\ reply \in IDs \cup {0} /\ eof \in BOOLEAN
  /\ done \in 0..Len(ids) /\ sent \subseteq DOMAIN ids
  /\ requested \subseteq DOMAIN ids /\ skipped \in BOOLEAN

BoundedInOrder ==
  /\ Len(queue) <= Capacity
  /\ active = IF phase \in {"working", "claimed"} THEN done + 1 ELSE 0
  /\ LET started == IF active = 0 THEN done ELSE active
     IN /\ started + Len(queue) = Len(ids)
        /\ \A i \in DOMAIN queue : queue[i] = started + i

OneReplyPerFrame ==
  /\ \A i, j \in Live : ids[i] = ids[j] => i = j
  /\ phase = "working" => active \notin duplicate
  /\ phase = "claimed" => (active \notin sent /\ reply = IF active \in duplicate THEN 0 ELSE ids[active])
  /\ sent \subseteq 1..done

\* Each accepted frame ends as a reply or its own cancellation, until output itself fails.
CancellationIsLocal ==
  /\ cancelled = requested /\ skipped
  /\ cancelled \cap (duplicate \cup sent) = {}
  /\ phase = "claimed" => active \notin cancelled
  /\ phase # "failed" => (1..done) \ sent = (1..done) \cap cancelled

EveryFrameEnds == \A i \in Numbers : (i <= Len(ids)) ~> (i <= done)
=============================================================================
