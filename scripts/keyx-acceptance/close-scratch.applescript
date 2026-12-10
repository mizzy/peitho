on run argv
  set keynoteApp to item 1 of argv
  using terms from application id "com.apple.Keynote"
    tell application keynoteApp
      repeat with d in (get documents)
        if name of d starts with "peitho-acc" then close d saving no
      end repeat
    end tell
  end using terms from
end run
