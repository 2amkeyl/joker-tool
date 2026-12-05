### Settings: the page's categories, sections, rows and their descriptions.
###
### Each line is a message: its id, then `=`, then the text. Translate the text only.
### Keep { $name }-style variables as they are; they can go anywhere in the sentence.
### The descriptions under a setting say what it does in a sentence or two; buttons and
### row titles have less room, so keep those short.

## The page and its categories

settings-playback = Playback
settings-lyrics = Lyrics
settings-appearance = Appearance
settings-general = General
settings-about = About
settings-advanced = Advanced
# The headings the categories are grouped under, down the side.
settings-group-listening = Listening
settings-group-look = Look
settings-group-app = App
# Above the settings a search finds, where a category's name goes otherwise.
settings-search-results = Search results
# Sections: what's shown (Content & ratings), and light or dark and the accent (Themes).
settings-content = Content
settings-colours = Colours
settings-no-match = No settings match "{ $query }"
settings-title = Settings
settings-search-box = Search settings
settings-clear = Clear
# A button above the settings, there while one changed here waits for the next start.
settings-restart-to-apply = Restart to apply

## Account

## Playback

settings-gapless-playback = Gapless playback
settings-gapless-playback-desc = Play consecutive songs without a pause between them, for albums and live sets that run together.
settings-crossfade-songs = Crossfade songs
settings-crossfade-songs-desc = Blend the end of each song into the start of the next.
settings-crossfade-length = Crossfade length
settings-crossfade-when-skipping = Crossfade when skipping
settings-crossfade-when-skipping-desc = Also fade into the next song when you skip ahead. Going back or picking a song still switches right away.
settings-skip-silence = Skip silence at the end
settings-skip-silence-desc = When a song goes quiet for a few seconds in its second half, go on to the next one. Skips long silent endings and the hidden tracks after them.
settings-keep-screen-on = Keep the screen on while music plays
settings-keep-screen-on-desc = While a song plays, the app asks the system to keep the display on, as it does for a music video. Either way, music asks the computer not to go to sleep.
settings-hide-explicit-songs = Hide explicit songs
settings-hide-explicit-songs-desc = Leave songs marked E out of lists, search, the queue and autoplay. Ones already playing finish.
settings-use-youtubes-restricted-mode = Use YouTube's Restricted Mode
settings-use-youtubes-restricted-mode-desc = Stricter: YouTube also leaves out whatever else it finds mature, not just explicit songs. Applies to pages loaded from now on.

## Song ratings

## Sound

settings-sound = Sound
settings-volume-normalization = Volume normalization
settings-logarithmic-volume = Logarithmic volume
settings-logarithmic-volume-desc = Space the volume slider out the way ears hear loudness, so quiet levels aren't squeezed into its first few pixels.
settings-fade-when-pausing = Fade when pausing
settings-fade-when-pausing-desc = Turn the music down when you pause, and back up when you play again, over a fifth of a second. Off, it stops and starts right away.
settings-output-device = Play on
settings-output-device-desc = Choose which speakers or headphones on this computer play music. If the selected device is unavailable, Joker Tool uses the Windows default.
settings-this-computer = This computer
settings-windows-default = Windows default
settings-normalization-off-desc = Songs play as loud as they were made. Normal brings them all to the same level, and Quiet to the same, lower one.
settings-normalization-normal-desc = Songs play at the same level: loud ones turned down, as on YouTube Music, and quiet ones up by as much as 6 dB.
settings-normalization-quiet-desc = Songs play at the same, lower level: loud ones turned down further, so quiet ones rarely need turning up.
# After the level's description, while a song plays: what normalization does to it. { $db } is a number of decibels, such as 3.2.
settings-normalization-song-no-figure = This song: no loudness figure from YouTube, so it plays as it is.
settings-normalization-song-level = This song: already at the level.
settings-normalization-song-up = This song: turned up { $db } dB.
settings-normalization-song-down = This song: turned down { $db } dB.
settings-headphone-crossfeed = Headphone crossfeed
settings-headphone-crossfeed-desc = Let each ear hear a little of the other side's bass, as from speakers in front of you, so songs panned hard to one side are easier on the ears over headphones.
settings-mono-audio = Mono audio
settings-mono-audio-desc = Play both channels in each ear: for one earbud, or hearing in one ear.
settings-balance = Balance
settings-balance-desc = Move the sound towards the left or right ear. It stays as loud overall: the side it moves towards gets louder as the other gets quieter.
settings-centre = Centre

## Equalizer

settings-equalizer = Equalizer
settings-equalizer-desc = Shape the sound from deep bass to treble. Only what you hear changes; it does not alter the stream.
settings-preset = Preset
settings-custom = Custom
settings-equalizer-preset = Equalizer preset
# The equalizer's presets.
settings-eq-flat = Flat
settings-eq-bass-boost = Bass boost
settings-eq-treble-boost = Treble boost
settings-eq-vocal = Vocal
settings-eq-rock = Rock
settings-eq-pop = Pop
settings-eq-electronic = Electronic
settings-eq-acoustic = Acoustic
settings-eq-classical = Classical
settings-eq-late-night = Late night
# Not shown: words a search in Settings finds the equalizer by.
settings-equalizer-search-words = Equalizer bands bass mids treble frequency
settings-prevent-clipping = Prevent clipping
settings-prevent-clipping-desc = Turn everything down by as much as the bands boost, so loud songs are less likely to crackle.
settings-0-db = 0 dB

## Playback speed

settings-playback-speed = Playback speed
settings-playback-speed-desc = Play songs faster or slower, or in another key, also from a button in the player bar. Lyrics stay in time. Back to normal each time Joker Tool starts.
settings-speed = Speed
settings-keep-pitch = Keep the pitch
settings-keep-pitch-desc = Faster or slower without sounding higher or lower. Off, the pitch changes with the speed, like a record.
settings-speed-pitch = Speed and pitch
settings-transpose = Transpose
settings-transpose-desc = Higher or lower by semitones, at the same speed. 12 is an octave.
## Music videos

settings-animated-covers = Animated covers
settings-skip-non-music-parts = Skip non-music parts
settings-skip-non-music-parts-desc = Jump over talking, skits and sponsor breaks in music videos, as marked by the SponsorBlock community. Album songs don't have any.

## Lyrics

settings-romanization = Romanization
settings-romanization-desc = Japanese, Korean, Chinese, Cyrillic and other scripts in Latin letters. Timed with the lyrics when the source has it.
settings-translation = Translation
settings-translation-desc = Use Google Translate for lyric translation and romanization.
settings-translate-into = Translate into
settings-text-size = Text size
settings-text-size-desc = Make the lyrics larger or smaller. Works on top of the theme's own size.
settings-larger = Larger
settings-smaller = Smaller
settings-line-weight = Line weight
settings-line-weight-desc = How bold the lyrics are, in place of the theme's own.
settings-theme-default = Theme default
settings-weight-light = Light
settings-weight-regular = Regular
settings-weight-medium = Medium
settings-weight-semibold = Semibold
settings-weight-bold = Bold
settings-weight-extra-bold = Extra bold
settings-translation-size = Translation size
settings-translation-size-desc = Make translated and romanized lines larger or smaller next to the lyrics. 100% is the theme's own.
settings-quick-line-changes = Quick line changes
settings-quick-line-changes-desc = The next lyric line moves into place quickly. When off, each style uses its own timing.
settings-lyrics-full-frame-rate = Lyrics at the screen's refresh rate
settings-lyrics-full-frame-rate-desc = Synced lyrics animate as fast as your screen refreshes, such as 144 fps on a 144 Hz monitor, instead of 60. Smoother on fast screens, for more CPU and graphics work.

## Lyrics timing

settings-lyrics-timing = Lyrics timing
settings-timing-offset = Timing offset
settings-timing-offset-desc = Shift all lyrics later (+) or earlier (−).
settings-later = Later
settings-earlier = Earlier

## Lyrics sources

## Appearance

settings-accent-desc-file = Follows the colours in theme.conf: the accent, the text and, if you like, the background. Save the file and the app follows in a couple of seconds. wallust or pywal can write it too.
settings-accent-desc-windows = The theme's colour, your Windows accent colour, a colour file, or one you pick.
settings-accent-desc = The theme's colour, a colour file, or one you pick.
settings-accent-colour = Accent colour
settings-edit-file = Edit file
settings-custom-accent-colour = Custom accent colour
settings-accent-coloured-controls = Accent-coloured controls
settings-accent-coloured-controls-desc = The play button and volume slider in the accent colour, like the progress line.
settings-always-show-seek-knob = Always show the seek knob
settings-always-show-seek-knob-desc = The knob on the progress line stays up, not only when you point at it, in themes that have one.
settings-centered-search-bar = Centered search bar
settings-centered-search-bar-desc = Put the search box in the middle of the top bar, instead of beside the navigation buttons.
settings-animated-background = Animated background
settings-animated-background-desc = The album art slowly drifts behind everything, in themes whose background moves.
settings-background-speed = Background speed
settings-background-speed-desc = How fast the background drifts, in themes whose background moves. 100% is the theme's own.
settings-faster = Faster
settings-slower = Slower
settings-background-brightness = Background brightness
settings-background-brightness-desc = Make the album art behind Now playing and the pages brighter or darker. 100% is the theme's own.
settings-brighter = Brighter
settings-darker = Darker
settings-animation-speed = Animation speed
settings-animation-speed-desc = How fast pages, menus and panels move and fade in. Lyrics keep time with the song. 100% is the theme's own.
settings-smooth-scrolling = Smooth scrolling
settings-smooth-scrolling-desc = A mouse wheel's notches glide. Off, each one scrolls at once. Touchpads scroll the same either way.
settings-flat-background = Flat background
settings-flat-background-desc = One colour behind the pages and Now playing, with no album art and no gradient.
settings-flat-background-colour = Background colour
settings-frosted-glass = Frosted glass
settings-frosted-glass-desc = Menus and floating bars blur what's behind them, in themes that use it. Off, they're a little more solid.
settings-pulse-with-the-music = Pulse with the music
settings-pulse-with-the-music-desc = The background swells with the beat, in themes whose background moves.
settings-visualizer = Visualizer
settings-visualizer-desc = Bars along the bottom of Now playing move with the music, in the accent colour.
settings-dim-bright-covers = Dim bright covers
settings-dim-bright-covers-desc = Darkens the background when the album art is bright, so the lyrics and titles over it stay easy to read. Dark covers are left as they are.
settings-font = Font
settings-font-desc = For the whole app and the lyrics. Any font installed on this PC works, e.g. one made for your language.
settings-themes = Themes
settings-zoom = Zoom
settings-zoom-desc = Makes everything bigger or smaller. Ctrl + plus and Ctrl + minus do the same, and Ctrl + 0 goes back to 100%.
settings-window-material-desc = Windows 11's material behind the pages, in place of the theme's background.
settings-window-material-desc-needs-opengl = Windows 11's material behind the pages. Needs OpenGL, not Vulkan.
settings-window-material = Window material
settings-window-material-restart-desc = The window gets its new material from the next start.
settings-themes-font = Theme's font
settings-installed-on-this-pc = Installed on this PC
settings-looking-for-fonts = Looking for fonts…

## Mini player

## App icon

settings-preview = Preview
## Connections

settings-song-info = Song info
settings-song-info-language = Song info language
settings-song-info-language-desc = The language song titles, artist and album names and YouTube Music's shelves come in, where YouTube Music has them in it.
settings-song-info-country = Song info country
settings-song-info-country-desc = The country charts and recommendations are for.

## Window

settings-window = Window
settings-open-on = Open on
settings-open-on-desc = The page the app opens to when it starts.
settings-home = Home
settings-autostart = Open when you sign in
settings-autostart-desc = Starts the app when you sign in to your computer. In the tray turns on Close to tray as well.
settings-autostart-off = Off
settings-autostart-window = In a window
settings-autostart-minimized = Minimized
settings-autostart-failed = Couldn't change what starts with your computer: { $error }
settings-collapse-sidebar = Collapse sidebar
settings-collapse-sidebar-desc = Show only icons in the sidebar, for narrow windows. The menu button at its top does the same.
settings-draw-with = Draw with { $api }
settings-renderer-restart-desc = The app draws with the new renderer from the next start.
settings-disable-rtss = Disable RTSS overlay
settings-disable-rtss-desc = Ask RivaTuner Statistics Server not to show its FPS and hardware overlay over this window.
settings-rtss-restart-desc = The RTSS overlay setting takes effect from the next start.

settings-open = Open

## Network

settings-network = Network
settings-backup-stream = Backup stream when songs stop
settings-backup-stream-desc = Signed in, when YouTube stops a song with a bot check (this can happen on a VPN), play it from a stream that comes with the video. Uses more data.
settings-backup-stream-prompt-title = Playback stopped
settings-backup-stream-prompt-body = YouTube stopped this song with a bot check, which can happen on a VPN. A backup stream can play it instead. It comes with the video, so it uses more data.
settings-backup-stream-prompt-enable = Turn on and retry
settings-backup-stream-prompt-settings = Settings
settings-backup-stream-prompt-dismiss = Not now
settings-proxy = Proxy
settings-proxy-use-system = Use Windows settings
settings-proxy-off = No proxy
settings-proxy-desc = Send everything Joker Tool fetches through a proxy: songs, lyrics, sign-in and Listen together.
settings-proxy-windows-uses = Windows is set to use { $proxy }.
settings-proxy-windows-none = Windows isn't set to use a proxy, so Joker Tool connects directly.
settings-proxy-environment-sets = The environment sets { $proxy }.
settings-proxy-environment-none = No HTTPS_PROXY or ALL_PROXY is set, so Joker Tool connects directly.
settings-windows-proxy = Windows proxy
settings-proxy-address = Proxy address
settings-address = Address
settings-saved = Saved
settings-save = Save
settings-proxy-password-note = A password in the address is kept in Windows Credential Manager.
settings-checking = Checking…
settings-proxy-test-desc = Checks that YouTube Music answers through this setting.
settings-test-connection = Test connection
settings-test = Test
settings-test-working = Working: YouTube Music answered in { $ms } ms.
settings-test-failed = Didn't connect: { $error }
# Under the proxy address, when it isn't one.
settings-proxy-not-an-address = that isn't a proxy address, like http://127.0.0.1:8080
settings-proxy-scheme = use an http:// or socks5:// address
settings-proxy-no-host = the address needs a host
settings-proxy-no-port = the address needs a port, like :8080
# After "Didn't connect: ", why the proxy didn't work. { $address } is its host and port.
settings-proxy-not-answering = nothing is answering at { $address }. Is the proxy running?
settings-proxy-timed-out = the proxy didn't answer in time.
settings-proxy-sign-in-refused = the proxy didn't accept the username or password.
settings-proxy-not-found = couldn't find that proxy's address.
settings-proxy-restart-desc = The new proxy setting is used from the next start.

## Storage

settings-cache-cleared = Cache cleared: { $size } freed
# How much the cache takes up, or a clear freed. { $size } is a number, such as 12 or 1.4.
settings-size-mb = { $size } MB
settings-size-gb = { $size } GB
settings-size-under-mb = Less than 1 MB
settings-storage = Storage
settings-clearing = Clearing…
settings-measuring = Measuring…
settings-cache = Cache
settings-clear-cache = Clear cache

## Keyboard shortcuts

settings-space = Space
settings-search = Search
settings-lyrics-and-now-playing = Lyrics and now playing

settings-about-tagline = A fast, native YouTube Music client.
settings-copy = Copy
settings-copy-version-tip = Double-click to copy the version
settings-version-copied = Version copied
settings-log-files = Log files
settings-log-files-desc = This run's Joker Tool.log and the last run's Joker Tool.prev.log, to attach to a bug report.
settings-about-themes-credit = Adapted from the Better Lyrics theme store; each card credits its creators
settings-background = Background
settings-about-background-credit = A port of Kawarp, MIT © Better Lyrics
settings-fonts-and-icons = Fonts and icons
settings-about-fonts-credit = Inter, DM Sans, Google Sans Flex, Figtree, Instrument Sans (SIL OFL 1.1) • Lucide (ISC)
# { $shown } is { $count } written with its thousands separators.

settings-about-lyrics-source = Lyrics source: LRCLIB
