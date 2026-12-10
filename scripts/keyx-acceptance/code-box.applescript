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
  repeat with i from 1 to (count of slides of d)
    set o to o & "slide " & i & " shapes=" & (count of shapes of slide i of d) & " text items=" & (count of text items of slide i of d) & linefeed
    repeat with sh in shapes of slide i of d
      set pp to position of sh
      set o to o & "   shape @" & (item 1 of pp) & "," & (item 2 of pp) & " " & (width of sh) & "x" & (height of sh) & linefeed
    end repeat
  end repeat
  export d to (POSIX file (outDir & "/before")) as slide images with properties {image format:PNG}
  set sh to shape 1 of slide 2 of d
  set pp to position of sh
  set position of sh to {(item 1 of pp), (item 2 of pp) + 120}
  export d to (POSIX file (outDir & "/moved")) as slide images with properties {image format:PNG}
  close d saving no
end tell
end using terms from
return o
end run
