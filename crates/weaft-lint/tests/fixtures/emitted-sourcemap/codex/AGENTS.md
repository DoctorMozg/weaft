Run the relevant checks before sharing changes.

## Prepare the change

Read the repository instructions and the task before opening an editor. Locate
the command or public interface that owns the behavior. Check its immediate
callers and the tests that describe current behavior. Write down anything about
the requested result that the existing code and tests leave ambiguous.

Reproduce the issue with an input a user can actually provide. Use the real
entry point and record the observed output, exit status, and relevant files.
If the issue comes from a particular working directory, path spelling, or
configuration, keep that detail in the reproduction. Keep temporary outputs
outside the checkout so the fixture is easy to rerun from a clean tree.

## Check the result

Make the smallest test that captures the observed failure. Run it before the
fix and check that the assertion fails for the expected reason. After the fix,
run the same test against the same input. Include an adjacent expected success
case when it helps show that the change preserved an existing contract.

Use the project's usual test commands for the affected crate. If the change
touches a shared library, also exercise one real downstream caller. For a
command that creates files, inspect the actual filenames and bytes in a fresh
output directory. For a command that reads a configuration file, include
the default settings and the smallest configuration that changes the outcome.

Run the formatter in check mode and run the configured lints. If a check fails
for an unrelated reason, save the command and its first useful diagnostic.
Confirm the failure against the initial revision if you can do so without
losing uncommitted work. Keep tool output useful by storing long logs separately
and citing the exact check that produced them.

## Report the evidence

Record the commands that passed and the cases they covered. Name the inputs
that matter, especially if behavior depends on file layout or the selected
host. If you could only run part of the matrix, say which parts remain
unverified. Point to the smallest reproducible fixture so a reviewer can
repeat the check without reading the entire implementation first.

If you verified a generated document, compare it to the output of the current
generator. Check the generated diff alongside the source change so formatting
updates and behavior updates can each be explained.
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