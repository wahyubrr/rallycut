on run argv
    set sourceFolder to POSIX file (item 1 of argv) as alias
    tell application "/System/Library/CoreServices/Finder.app"
        set targetFolder to folder (sourceFolder as text)
        open targetFolder
        set w to container window of targetFolder
        set current view of w to icon view
        set toolbar visible of w to false
        set statusbar visible of w to false
        set bounds of w to {160, 140, 720, 440}
        set opts to icon view options of w
        set arrangement of opts to not arranged
        set icon size of opts to 112
        set text size of opts to 14
        set position of item "RallyCut.app" of targetFolder to {140, 120}
        set position of item "Applications" of targetFolder to {420, 120}
        update targetFolder without registering applications
        delay 1
        close w
        delay 1
    end tell
end run
