# README demo: six real metallum runs against Metal Archives for Metallica and Ride the Lightning.
# Rebuilt by assets/readme/build-media.sh, which first warms a scratch cache (DEMO_HOME) with the same
# commands so the recording shows real, cached output without paced network waits.
Output assets/readme/.raw/demo.mp4

Require zsh
Require jq

Set Shell "bash"
Set Theme {"name": "ghostty Breeze", "black": "#31363b", "red": "#ed1515", "green": "#11d116", "yellow": "#f67400", "blue": "#1d99f3", "magenta": "#9b59b6", "cyan": "#1abc9c", "white": "#eff0f1", "brightBlack": "#7f8c8d", "brightRed": "#c0392b", "brightGreen": "#1cdc9a", "brightYellow": "#fdbc4b", "brightBlue": "#3daee9", "brightMagenta": "#8e44ad", "brightCyan": "#16a085", "brightWhite": "#fcfcfc", "background": "#1e1e1e", "foreground": "#eff0f1", "selection": "#31363b", "cursor": "#eff0f1"}
Set FontSize 26
Set Width 2450
Set Height 900
Set Padding 28
Set TypingSpeed 28ms

Hide
Type "exec zsh -f"
Enter
Type `PROMPT=$'%{\e[38;2;246;211;145m%}metallum-rs%{\e[0m%}\n%{\e[1;38;2;181;83;78m%}›%{\e[0m%} '`
Enter
Type "export HOME=$DEMO_HOME PATH=$PWD/app/target/release:/opt/homebrew/bin:/usr/bin:/bin"
Enter
Type "clear"
Enter
Show

Sleep 500ms
Type `metallum band "Metallica" --album "Ride the Lightning" -s name,country_of_origin,genre,status,formed_in,current_label -f table`
Sleep 400ms
Enter
Sleep 4500ms
Hide
Type "clear"
Enter
Show

Sleep 500ms
Type `metallum album "Ride the Lightning" --artist "Metallica" -f markdown | head -20`
Sleep 400ms
Enter
Sleep 4500ms
Hide
Type "clear"
Enter
Show

Sleep 500ms
Type `metallum album "Ride the Lightning" --artist "Metallica" --view compact | jq -r '.entity.fields.songs[] | "\(.position) \(.title)  \(.duration)"'`
Sleep 400ms
Enter
Sleep 4500ms
Hide
Type "clear"
Enter
Show

Sleep 500ms
Type `metallum band "Metallica" --album "Ride the Lightning" -s members -f table`
Sleep 400ms
Enter
Sleep 4500ms
Hide
Type "clear"
Enter
Show

Sleep 500ms
Type `metallum similar "Metallica" --album "Ride the Lightning" | jq -r '.rows[].cells[0:3] | join("  ·  ")' | head -8`
Sleep 400ms
Enter
Sleep 4500ms
Hide
Type "clear"
Enter
Show

Sleep 500ms
Type `metallum links "Metallica" --album "Ride the Lightning" | jq -r '.links[] | "\(.text)  \(.url)"' | head -6`
Sleep 400ms
Enter
Sleep 4500ms
Sleep 1500ms
