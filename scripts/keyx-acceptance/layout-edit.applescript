on run argv
set keynoteApp to item 3 of argv
set outDir to item 1 of argv
set scratchName to item 2 of argv
set lib to load script (POSIX file (outDir & "/../lib.scpt"))
set lib's keynoteApp to keynoteApp
set d to lib's findDoc(scratchName)
if d is missing value then error "NO DOC: " & scratchName
set o to ""
using terms from application id "com.apple.Keynote"
tell application keynoteApp
  set L to slide layout "layout" of d
  set position of text item 1 of L to {100, 60}
  set size of object text of text item 1 of L to 30
  set font of object text of text item 1 of L to "Courier"
  set color of object text of text item 1 of L to {65535, 0, 0}
  set position of text item 2 of L to {100, 120}
  set color of object text of text item 2 of L to {0, 0, 65535}
  set position of text item 3 of L to {200, 350}
  set position of text item 4 of L to {500, 492}
  set position of image 1 of L to {300, 400}
  delay 1
  set o to o & "AFTER LAYOUT EDIT" & linefeed
  repeat with i from 1 to (count of slides of d)
    set titleFont to lib's titleFontName(slide i of d)
    set o to o & "  slide " & i & " title-font=" & titleFont & linefeed & lib's describe(slide i of d)
  end repeat
  set o to o & "  LAYOUT" & linefeed & lib's describe(L)
  export d to (POSIX file (outDir & "/after-layout")) as slide images with properties {image format:PNG}
end tell
end using terms from
return o
end run
