# Working on Hybridscale

Use English for source, issues and releases. Maintain the English operator
guide in `docs/` and its Simplified Chinese counterpart in `docs/zh/` together.
Keep filenames, commands and example data in sync across languages. Work on
a topic branch. Keep machine-specific data and credentials out of examples
and logs. Use synthetic fixtures for tests.

Keep discovery, authorization, pure planning and host I/O separate. A failed
observation is not an instruction to remove state. Do not replace other
programs' network rules, routes or device settings.

Review changes independently before publishing. Use CI for compilation and
tests in shared development workspaces. Validate networking changes on isolated
hosts before live rollout. Record which paths have actually been exercised.
