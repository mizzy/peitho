on run argv
set keynoteApp to item 4 of argv
set scratchName to item 3 of argv
set nm to item 1 of argv
set outPath to item 2 of argv
using terms from application id "com.apple.Keynote"
tell application keynoteApp
  set d to missing value
  repeat 30 times
    repeat with x in documents
      if name of x is scratchName or name of x starts with (scratchName & ".") then set d to contents of x
    end repeat
    if d is not missing value then exit repeat
    delay 1
  end repeat
  if d is missing value then error "NO DOC: " & nm
  export d to (POSIX file outPath) as PDF with properties {PDF image quality:Best}
  close d saving no
  return "ok"
end tell
end using terms from
end run
