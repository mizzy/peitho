on run argv
set keynoteApp to item 3 of argv
set outDir to item 1 of argv
set scratchName to item 2 of argv
set lib to load script (POSIX file (outDir & "/../lib.scpt"))
set lib's keynoteApp to keynoteApp
set d to lib's findDoc(scratchName)
if d is missing value then error "NO DOC: " & scratchName
using terms from application id "com.apple.Keynote"
tell application keynoteApp
  export d to (POSIX file (outDir & "/before")) as slide images with properties {image format:PNG}
  set b to default body item of slide 1 of d
  set paragraph 2 of object text of b to "Second" & return & "Inserted after second"
  set paragraph 5 of object text of b to "Nested two" & return & "Nested three"
  set last paragraph of object text of b to "Third" & return & "Fourth"
  set b2 to default body item of slide 2 of d
  set paragraph 1 of object text of b2 to "Three" & return & "Inserted after three"
  set last paragraph of object text of b2 to "Eight" & return & "Appended nine"
  export d to (POSIX file (outDir & "/after")) as slide images with properties {image format:PNG}
  close d saving no
end tell
end using terms from
return "ok"
end run
