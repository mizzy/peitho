-- Keep the three validated mixed-deck actions in one call so cleanup follows them.
on run argv
  set outDir to item 1 of argv
  set scratchName to item 2 of argv
  set replacementPath to item 3 of argv
  set scriptDir to item 4 of argv
  set keynoteApp to item 5 of argv
  log (run script (POSIX file (scriptDir & "/layout-record.scpt")) with parameters {outDir, scratchName, keynoteApp})
  log (run script (POSIX file (scriptDir & "/layout-edit.scpt")) with parameters {outDir, scratchName, keynoteApp})
  log (run script (POSIX file (scriptDir & "/table-picture-reorder.scpt")) with parameters {outDir, scratchName, replacementPath, keynoteApp})
end run
