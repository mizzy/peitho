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
  set tb to table 1 of slide 1 of d
  set o to o & "TABLE rows=" & (row count of tb) & " cols=" & (column count of tb) & " header rows=" & (header row count of tb) & linefeed
  repeat with r from 1 to (row count of tb)
    set o to o & "  row " & r & " h=" & (height of row r of tb) & ": "
    repeat with c from 1 to (column count of tb)
      set ce to cell c of row r of tb
      set o to o & "[" & (value of ce) & " w=" & (width of column c of tb) & " font=" & (font name of ce) & " " & (font size of ce) & "]"
    end repeat
    set o to o & linefeed
  end repeat
  set value of cell 1 of row 2 of tb to "Matrix cell edited"
  set o to o & "  after edit: " & (value of cell 1 of row 2 of tb) & " table " & (width of tb) & "x" & (height of tb) & linefeed
  -- picture replace
  set im to image 1 of slide 2 of d
  set pp to position of im
  set o to o & "IMAGE before " & (file name of im) & " " & (width of im) & "x" & (height of im) & " @" & (item 1 of pp) & "," & (item 2 of pp) & linefeed
  set file name of im to (POSIX file replacementPath)
  delay 1
  set im to image 1 of slide 2 of d
  set pp to position of im
  set o to o & "IMAGE after " & (file name of im) & " " & (width of im) & "x" & (height of im) & " @" & (item 1 of pp) & "," & (item 2 of pp) & linefeed
  -- numbers
  set o to o & "NUMBERS showing: "
  repeat with i from 1 to (count of slides of d)
    set o to o & (slide number of slide i of d) & ":" & (title showing of slide i of d) & " "
  end repeat
  set o to o & linefeed
  move slide 3 of d to before slide 1 of d
  set ns to make new slide at end of slides of d with properties {base layout:(slide layout "layout" of d)}
  set o to o & "after move: titles in order: "
  repeat with i from 1 to (count of slides of d)
    set ttl to ""
    try
      set ttl to object text of default title item of slide i of d
    end try
    set o to o & i & "=" & ttl & " | "
  end repeat
  set o to o & linefeed
  export d to (POSIX file (outDir & "/after-edits")) as slide images with properties {image format:PNG}
  close d saving no
end tell
end using terms from
return o
end run
