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
  set o to o & "BEFORE" & linefeed
  repeat with i from 1 to (count of slides of d)
    set titleFont to lib's titleFontName(slide i of d)
    set o to o & "  slide " & i & " layout=" & (name of base layout of slide i of d) & " title-font=" & titleFont & linefeed & lib's describe(slide i of d)
  end repeat
  set L to slide layout "layout" of d
  set o to o & "  LAYOUT" & linefeed & lib's describe(L)
  export d to (POSIX file (outDir & "/before")) as slide images with properties {image format:PNG}
end tell
end using terms from
return o
end run
