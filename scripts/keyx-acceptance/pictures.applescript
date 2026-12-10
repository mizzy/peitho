on run argv
set keynoteApp to item 4 of argv
set outDir to item 1 of argv
set scratchName to item 2 of argv
set replacementPath to item 3 of argv
set lib to load script (POSIX file (outDir & "/../lib.scpt"))
set lib's keynoteApp to keynoteApp
set d to lib's findDoc(scratchName)
if d is missing value then error "NO DOC: " & scratchName
set o to ""
using terms from application id "com.apple.Keynote"
tell application keynoteApp
  repeat with i from 1 to (count of slides of d)
    set o to o & "  slide " & i & linefeed & lib's describe(slide i of d)
  end repeat
  export d to (POSIX file (outDir & "/before")) as slide images with properties {image format:PNG}
  repeat with i in {1, 2, 3}
    set im to image 1 of slide i of d
    set file name of im to (POSIX file replacementPath)
  end repeat
  delay 1
  set o to o & "AFTER REPLACE" & linefeed
  repeat with i from 1 to (count of slides of d)
    set o to o & "  slide " & i & linefeed & lib's describe(slide i of d)
  end repeat
  export d to (POSIX file (outDir & "/after")) as slide images with properties {image format:PNG}
  close d saving no
end tell
end using terms from
return o
end run
