---
name: a
description: Validate changes locally.
---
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
