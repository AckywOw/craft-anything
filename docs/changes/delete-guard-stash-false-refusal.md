# Auto mode refuses fewer harmless commands, and says why when it refuses

What changed: a builder's command that keeps a result for later (`S=$(git stash list)`) is no longer
refused as a delete when every program in it is known to delete nothing outside the project. When
something is refused, the notice says whether Auto mode or this project's approvals refused it.
Why: such commands were refused though they delete nothing outside, and the notice gave no reason.
How to change it back: it has no switch of its own; to be asked about every command that isn't a usual
build command, use Approvals or type `/approvals commands ask`.
PR: #3466
