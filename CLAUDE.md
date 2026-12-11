# My desktop environment
I am writing a simple desktop environment (mostly for myself but it should be portable and should not depend on a particular system). It already has the compositor (local repo at ~/compositor, remote origin at github/litvinov-git/compositor) and the music player (~/player, github/litvinov-git/mpdgrid), and the deskkit library and demo which is currently in the same repo as the player. There is also a lock which is currently built into the compositor. There are many more tools and things to come, including:
- the hub which would serve as a launcher and a portal for quick access to all of the tools, always living in the surface under the usual wayland clients so it shows up on an empty workspace in full screen
- the compositor ctl and ipc protocol allowing the tools to communicate with the compositor
- screenshots tool with region selection
- sound settings panel
- full featured iwd or network manager frontend
- quick audio settings
- possibly a full pipewire jack frontend
- file manager, a cli and a gui one

This directory is going to be the project directory for the entire DE project. 
