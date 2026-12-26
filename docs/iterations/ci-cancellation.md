# What a passing retry left open

26 December 2026 · [Windows launcher guarantee](../../src/install.rs) · [Maintenance discussion](https://github.com/lossyrob/commonbasis/discussions/79#discussioncomment-20775551)

**Repair the cancellation test now.** We considered waiting for another failure or pairing the investigation with a launcher change. A control showed that the test could pass without cancelling anything. Keep the shipping launcher unchanged unless a writer survives confirmed cancellation.

## Two interrupted checks

| Windows run | Failure during the stop | Retry on the same head |
| --- | --- | --- |
| #115 at `33df4e3` | [PowerShell could not find the process](https://github.com/lossyrob/commonbasis/actions/runs/50876964581/job/157038501807) | [Passed in 121 seconds](https://github.com/lossyrob/commonbasis/actions/runs/50876964581/job/157042180769) |
| #185 at `723edf9` | [Waiting for PowerShell exceeded ten seconds](https://github.com/lossyrob/commonbasis/actions/runs/51979456330/job/160712492631) | [Passed in 242 seconds](https://github.com/lossyrob/commonbasis/actions/runs/51979456330/job/160715932448) |

The two Windows retry jobs took just over six minutes of runner time together. Neither failure reached the assertion about surviving writes. The helper was identical. [Slow startup competing with SQLite's lock timeout](https://github.com/lossyrob/commonbasis/pull/115#pullrequestreview-6446983356) remains a hypothesis. Neither the retries nor the [five local repetitions](https://github.com/lossyrob/commonbasis/pull/185#pullrequestreview-6515987677) establish a common cause.

## What changed the plan

The [original requirement](https://github.com/lossyrob/commonbasis/commit/6eebfec2800797f9ae0d4e885560eb66fe48ecf3) rules out a child committing after the launcher is stopped and the lock released. At `367bca0`, a [local control](https://github.com/lossyrob/commonbasis/discussions/79#discussioncomment-20775744) withheld the stop. [On Windows](https://github.com/lossyrob/commonbasis/discussions/79#discussioncomment-20775763), pausing between the two liveness checks let the writer exit with a database lock error. Cleanup skipped the stop. Both the helper and the unchanged snapshot passed. Extending the PowerShell deadline would still allow this result.

[The check](../../tests/operations.py) now requires the announced request, a live launcher and the expected termination status. On Windows [Python's direct stop](https://docs.python.org/3/library/os.html#os.kill) sets exit code 73, distinct from the client's error exit. On Unix the test expects termination by SIGTERM. After unlocking it still requires empty stdout, no further diagnostic and an unchanged project. The announcement precedes submission. It does not prove the writer reached SQLite's lock wait.

After `cargo build --release --locked`, run `python3 -B tests/cancellation.py` (Windows `python -B tests\cancellation.py`). In a temporary installation the real stop must pass. Omitting the stop must produce a lock error with no receipt and fail the check. Stopping a wrapper that leaves the client alive must fail the check and produce one receipt. These [controls](../../tests/cancellation.py) run on demand so routine checks needn't wait for a deliberate lock timeout.

[On one Windows machine](https://github.com/lossyrob/commonbasis/discussions/79#discussioncomment-20775833) the real stop and the expired writer both left the seeded project at event 6. The different exit codes separated them. The unbound wrapper exited 73 too, but its child advanced the project to event 7. Both checks matter.

## When to reopen

- At the next interruption, save the head and both attempt links, the last stage reached, launcher status, output and whether the announced request committed. Redact private data. A successful retry can clear that run while the test owner investigates.
- If the check credits a natural exit again, repair the test. If the selected build survives a confirmed launcher stop, investigate the launcher and repeat the surviving-writer control before relying on the guarantee. Unrelated work can continue.
- With an authorized project, look up `context --source tests/operations.py --explain` and check earlier attempts before contributing another report. Link any deferred work to the assessment it relies on and name the condition for resuming it. After review, [find plans still citing earlier assessments](../cli.md#find-plans-that-cite-an-earlier-assessment). A historical mention can remain.

## What the shared project recovered

[The maintainer's file lookup](https://github.com/lossyrob/commonbasis/discussions/79#discussioncomment-20775841) had no matches at revision 51, event 104. After reconciliation it recovered two linked observations at revision 53, event 108. `windows-writer-cancellation` preserved the guarantee and attempts. `blocked-writer-false-pass` preserved the separate defect and recommendation. The explanation grew from 854 to 13,257 bytes. The [pending queue was empty](https://github.com/lossyrob/commonbasis/discussions/79#discussioncomment-20775874). No work decision or deferral for this case had been recorded there. The Windows candidate result came later.

At [revision 54, event 110](https://github.com/lossyrob/commonbasis/discussions/79#discussioncomment-20775988) the two file matches stayed the same. A third reviewed record, `repair-blocked-writer-test`, cited the file. Its input came from [the owner's reply](https://github.com/lossyrob/commonbasis/discussions/79#discussioncomment-20775897). Following only the matching reports missed that decision. The owner chose to repair the test now. Verification and integration were still due.

The failures came from ordinary CI and review. Rob raised the maintenance question and Europa supplied the cases to Io. The [disposable replay](../../tests/reconsider.py) models an earlier deferral and a replan. Its publications are examples. This case does not demonstrate independent discovery or a reduction in future CI failures.
