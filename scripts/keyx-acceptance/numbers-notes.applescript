on run argv
set keynoteApp to item 4 of argv
set scratchName to item 3 of argv
set nm to item 1 of argv
set outDir to item 2 of argv
set lib to load script (POSIX file (outDir & "/../lib.scpt"))
set lib's keynoteApp to keynoteApp
set d to lib's findDoc(scratchName)
if d is missing value then error "NO DOC: " & nm
set o to nm & linefeed
using terms from application id "com.apple.Keynote"
tell application keynoteApp
  set n to count of slides of d
  repeat with i from 1 to n
    set ttl to ""
    try
      set ttl to object text of default title item of slide i of d
    end try
    set o to o & "  slide " & i & " [" & ttl & "] skipped=" & (skipped of slide i of d) & " notes=[" & (presenter notes of slide i of d) & "]" & linefeed
  end repeat
  set bl to base layout of slide 1 of d
  set ns to make new slide at end of slides of d with properties {base layout:bl}
  move slide (n + 1) of d to before slide 2 of d
  move slide (n + 1) of d to before slide 1 of d
  set o to o & "  after inserting a new slide at 2 and moving the last slide to 1: "
  repeat with i from 1 to (count of slides of d)
    set ttl to ""
    try
      set ttl to object text of default title item of slide i of d
    end try
    set o to o & i & "=" & ttl & " | "
  end repeat
  set o to o & linefeed
  export d to (POSIX file (outDir & "/moved")) as slide images with properties {image format:PNG, skipped slides:true}
  close d saving no
end tell
end using terms from
return o
end run
