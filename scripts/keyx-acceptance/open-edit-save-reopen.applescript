on run argv
  set keynoteApp to item 5 of argv
  set nm to item 2 of argv
  set outDir to item 3 of argv
  set scratchName to item 4 of argv
  set keyPath to outDir & "/" & scratchName & "-edited.key"
  set stepName to "find scratch document"
  try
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
        set stepName to "read imported document"
        set n to count of slides of d
        log (nm & ": opened slides=" & n)
        set lays to ""
        repeat with l in slide layouts of d
          set lays to lays & (name of l) & ","
        end repeat
        log (nm & ": layouts=" & lays)
        set stepName to "export imported slides"
        export d to (POSIX file (outDir & "/" & nm & "-img")) as slide images with properties {image format:PNG, skipped slides:true}

        set stepName to "edit first-slide title"
        set s1 to slide 1 of d
        set t to missing value
        -- Zero means the default title; otherwise remember the fallback text index.
        set titleTextIndex to 0
        try
          set t to default title item of s1
          set oldTitle to (object text of t) as text
        on error
          set t to missing value
        end try
        if t is not missing value then
          set expectedTitle to oldTitle & " edited"
          set object text of t to expectedTitle
        else
          set lastEditError to "no text items"
          repeat with i from 1 to (count of text items of s1)
            try
              set candidate to text item i of s1
              set expectedTitle to ((object text of candidate) as text) & " edited"
              set object text of candidate to expectedTitle
              set t to candidate
              set titleTextIndex to i
              exit repeat
            on error editError
              set lastEditError to editError
            end try
          end repeat
          if t is missing value then error "no editable title or text item: " & lastEditError
        end if
        set editedTitle to (object text of t) as text
        log (nm & ": title-after-edit=[" & editedTitle & "] expected=[" & expectedTitle & "] text-index=" & titleTextIndex)
        considering case
          if editedTitle is not expectedTitle then error "title expected [" & expectedTitle & "], got [" & editedTitle & "]"
        end considering

        set stepName to "add slide"
        set bl to base layout of s1
        set ns to make new slide at end of slides of d with properties {base layout:bl}
        set expectedCount to n + 1
        set addedCount to count of slides of d
        log (nm & ": after-add slides=" & addedCount & " expected=" & expectedCount)
        if addedCount is not expectedCount then error "slide count expected " & expectedCount & ", got " & addedCount

        set stepName to "save edited document at " & keyPath
        save d in (POSIX file keyPath)
        set stepName to "close saved document"
        close d saving no
        delay 2
        set stepName to "reopen saved document at " & keyPath
        set d2 to open (POSIX file keyPath)
        delay 6
        set stepName to "check reopened slide count"
        set reopenedCount to count of slides of d2
        log (nm & ": reopened slides=" & reopenedCount & " expected=" & expectedCount)
        if reopenedCount is not expectedCount then error "slide count expected " & expectedCount & ", got " & reopenedCount
        set stepName to "check reopened title"
        if titleTextIndex is 0 then
          set reopenedTitle to (object text of default title item of slide 1 of d2) as text
        else
          set reopenedTitle to (object text of text item titleTextIndex of slide 1 of d2) as text
        end if
        log (nm & ": reopened-title=[" & reopenedTitle & "] expected=[" & expectedTitle & "]")
        considering case
          if reopenedTitle is not expectedTitle then error "title expected [" & expectedTitle & "], got [" & reopenedTitle & "]"
        end considering
        set stepName to "close reopened document"
        close d2 saving no
      end tell
    end using terms from
  on error stepError number errorNumber
    error nm & ": " & stepName & ": " & stepError number errorNumber
  end try
  return nm & ": open/edit/save/reopen checks passed"
end run
