property keynoteApp : ""

on findDoc(nm)
  using terms from application id "com.apple.Keynote"
tell application keynoteApp
    repeat 40 times
      repeat with x in documents
        if name of x is nm or name of x starts with (nm & ".") then return contents of x
      end repeat
      delay 1
    end repeat
  end tell
end using terms from
  error "NO DOC: " & nm
end findDoc
on titleFontName(s)
  using terms from application id "com.apple.Keynote"
    tell application keynoteApp
      try
        return (font of object text of default title item of s) as text
      on error
        return (font of object text of text item 1 of s) as text
      end try
    end tell
  end using terms from
end titleFontName
on describe(s)
  set o to ""
  using terms from application id "com.apple.Keynote"
tell application keynoteApp
    set k to 0
    repeat with t in text items of s
      set k to k + 1
      set p to position of t
      set txt to ""
      try
        set txt to (object text of t) as text
      end try
      if (length of txt) > 24 then set txt to text 1 thru 24 of txt
      set sz to ""
      set col to ""
      try
        set sz to (size of object text of t) as text
        set c to color of object text of t
        set col to ((item 1 of c) div 257) & "," & ((item 2 of c) div 257) & "," & ((item 3 of c) div 257)
      end try
      set o to o & "    text" & k & " @" & (item 1 of p) & "," & (item 2 of p) & " w" & (width of t) & " h" & (height of t) & " size=" & sz & " rgb=" & (col as text) & " '" & txt & "'" & linefeed
    end repeat
    set k to 0
    repeat with im in images of s
      set k to k + 1
      set p to position of im
      set o to o & "    image" & k & " @" & (item 1 of p) & "," & (item 2 of p) & " " & (width of im) & "x" & (height of im) & " file=" & (file name of im) & linefeed
    end repeat
    repeat with tb in tables of s
      set p to position of tb
      set o to o & "    table @" & (item 1 of p) & "," & (item 2 of p) & " " & (width of tb) & "x" & (height of tb) & " rows=" & (row count of tb) & " cols=" & (column count of tb) & linefeed
    end repeat
  end tell
end using terms from
  return o
end describe
