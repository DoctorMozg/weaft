---
name: b
description: Keep changes focused.
---
Keep each change focused on the requested behavior.

## Review the diff

Read the diff from the caller's point of view. For every changed interface,
identify the inputs it accepts and the outputs or errors a caller will see.
Then check the caller that owns each error path. An error should identify the
operation and input that failed, with enough detail for the caller to recover.

Keep changes in the component that owns the behavior. Reuse the existing
representation when it still describes the new case accurately. When several
callers use a helper, trace each call site before changing the helper's inputs
or return value. Keep tests for the behavior that existing callers rely on.

Check the handling of empty input, malformed input, and boundaries the caller
can reach. In code that writes files, consider whether a later failure could
leave an output from an earlier run looking current. Verify the state after
success, then verify the state after a controlled failure and retry. Use
temporary directories and inputs the test creates locally.

## Review output

Compare the public output for the same input before and after the change.
Report intended differences by name, with a small example where useful.
Check other modes that share the same code path. For machine-readable output,
use a consumer that validates the documented shape and check the values that
the caller actually needs.

Check whether output order depends on traversal order or a collection's
iteration order. Rebuild with a different output directory when directory
paths should be absent from the result. Compare file contents directly. If a
file contains a digest, compute that digest from the output file independently
and compare it with the reported value.

## Finish the review

Point to the exact line or behavior behind each finding. Describe a concrete
input, what happens, and which approved expectation it violates. Group
observations about the same underlying issue so one fix can resolve them.
Keep optional improvements separate from problems that need a repair before
the change can ship.

Check the final patch for temporary files, generated build outputs, and
unrelated formatting changes. Confirm that every edited file is in scope and
that the reported verification applies to the final contents. If the branch
changed after verification, rerun the relevant checks at the new revision and
update the result before sharing it.
