on run argv
set keynoteApp to item 3 of argv
set nm to item 1 of argv
set outDir to item 2 of argv
using terms from application id "com.apple.Keynote"
tell application keynoteApp
  set d to missing value
  repeat 40 times
    repeat with x in documents
      if name of x is nm or name of x starts with (nm & ".") then set d to contents of x
    end repeat
    if d is not missing value then exit repeat
    delay 1
  end repeat
  if d is missing value then error "NO DOC: " & nm
  set n to count of slides of d
  export d to (POSIX file outDir) as slide images with properties {image format:PNG, skipped slides:true}
  close d saving no
  return "slides=" & n
end tell
end using terms from
end run
