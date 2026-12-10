on run argv
set keynoteApp to item 4 of argv
set nm to item 1 of argv
set outDir to item 2 of argv
set scratchName to item 3 of argv
set out to ""
using terms from application id "com.apple.Keynote"
tell application keynoteApp
  set d to missing value
  repeat 40 times
    repeat with x in documents
      if name of x is scratchName or name of x starts with (scratchName & ".") then set d to contents of x
    end repeat
    if d is not missing value then exit repeat
    delay 1
  end repeat
  if d is missing value then error "NO DOC: " & nm
  set n0 to count of slides of d
  set out to out & nm & " slides=" & n0 & linefeed
  set layNames to {}
  repeat with l in slide layouts of d
    set end of layNames to (name of l)
  end repeat
  repeat with ln in layNames
    set ns to make new slide at end of slides of d with properties {base layout:(slide layout (ln as text) of d)}
    set desc to ""
    repeat with t in text items of ns
      set p to position of t
      set desc to desc & "[text " & (item 1 of p) & "," & (item 2 of p) & " w" & (width of t) & " '" & (object text of t) & "']"
    end repeat
    repeat with im in images of ns
      set p to position of im
      set desc to desc & "[image " & (item 1 of p) & "," & (item 2 of p) & " " & (width of im) & "x" & (height of im) & "]"
    end repeat
    set out to out & "  layout " & ln & " -> slide " & (slide number of ns) & " items=" & (count of iWork items of ns) & " " & desc & linefeed
  end repeat
  export d to (POSIX file (outDir & "/" & nm & "-new")) as slide images with properties {image format:PNG, skipped slides:true}
  close d saving no
end tell
end using terms from
return out
end run
