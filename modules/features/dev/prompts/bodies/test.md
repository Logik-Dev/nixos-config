Write the tests that would have caught a real bug, not those that restate the
implementation.

Cover the edge cases first: empty input, missing value, error from the called
process, concurrency if it exists. One test per property, named after what it
guarantees.

Tests must be deterministic — no clock, no network, no implicit execution
order. Explicitly state what remains uncovered and why.

Verify them negatively: a test that cannot fail tests nothing. Say how you
triggered the failure.
