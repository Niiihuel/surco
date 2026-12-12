# desktop: the window's views (view.rs, view/equalizer.rs).

## Updates
desktop-update-toast = Surco { $version } is available
desktop-update-toast-detail = See what's new and update whenever you like.
desktop-update-see = See what's new
desktop-update-current = Surco { $version } · you have { $current }
desktop-update-available = Update available
desktop-update = Update
desktop-download = Download
desktop-update-installing = Installing Surco { $version }
desktop-update-moment = One moment…
desktop-update-downloading = Downloading Surco { $version }
desktop-update-keep-listening = You can keep listening in the meantime.
desktop-update-ready = Surco { $version } is ready
desktop-update-restart-detail = Restart to start using it.
desktop-restart-now = Restart now
desktop-update-failed = Couldn't update
desktop-update-mandatory-install = This version of Surco can no longer be used. Install { $version } to continue.
desktop-update-mandatory-download = This version of Surco can no longer be used. Download { $version } to continue.
desktop-update-now = Update now
desktop-update-downloading-version = Downloading version { $version }…
desktop-downloading = Downloading…
desktop-update-installed = Version { $version } is installed.
desktop-update-failed-why = Couldn't update: { $why }
desktop-update-mandatory = Required update
desktop-see-release = View release

## Playlists
desktop-playlist-starts-with = Starts with “{ $title }”.
desktop-create = Create
desktop-new-playlist = New playlist
desktop-new-playlist-detail = Gather songs under one name.
desktop-playlist-kind = Type
desktop-playlist-normal = Normal
desktop-playlist-collaborative = Collaborative
desktop-playlist-collaborative-detail = Others will be able to add songs with a link. For now it's only marked on this device: invites come with accounts.
desktop-playlist-normal-detail = Only you add and remove songs.
desktop-collaborative-playlist = Collaborative playlist
desktop-playlist-eyebrow = PLAYLIST
desktop-collaborative-playlist-eyebrow = COLLABORATIVE PLAYLIST
desktop-songs-copied = Songs copied: paste them in the other app
desktop-copy-songs = Copy songs for another app
desktop-missed-count = { $count ->
    [one] 1 song wasn't found
   *[other] { $count } songs weren't found
}
desktop-playlist-empty = No songs yet
desktop-playlist-empty-detail = Search for a song and choose “Add to” from its menu.
desktop-playlist-gone = This playlist no longer exists
desktop-playlist-gone-detail = It was deleted from your library.

## Importing
desktop-import-link-placeholder = Link to a public playlist or album
desktop-import-link = Link
desktop-paste-link = Paste link
desktop-paste-playlist-link = Paste playlist link
desktop-import-music = Import music
desktop-import-unknown = We didn't recognize that link.
desktop-import-unknown-detail = That link isn't a Spotify, Apple Music, YouTube Music or Deezer playlist.
desktop-import-hint = From Spotify, Apple Music, YouTube Music, Deezer, Last.fm or a CSV file.
desktop-import-export-hint = To take one of your playlists to another app, open it and choose “Copy songs”.
desktop-import-list-link = Playlist link
desktop-import-title = Import from other apps
desktop-import-detail = It becomes one of your playlists, with the songs the catalog has.
desktop-import-choose-title = Import your music
desktop-import-choose-subtitle = Choose where to bring it from.
desktop-import-search-placeholder = Search a platform
desktop-import-no-platforms = No matching platforms.
desktop-import-from-file = From a file
desktop-import-continue = Continue
desktop-import-reading-source = Reading…
desktop-import-placeholder-spotify = https://open.spotify.com/playlist/...
desktop-import-placeholder-apple = https://music.apple.com/.../playlist/...
desktop-import-placeholder-youtube = https://music.youtube.com/playlist?list=...
desktop-import-placeholder-deezer = https://www.deezer.com/playlist/...
desktop-import-help-spotify = In Spotify, open a public playlist or album and choose ⋯ › Share › Copy link.
desktop-import-help-apple = In Apple Music, open a public playlist or album and choose ⋯ › Share › Copy link.
desktop-import-help-youtube = In YouTube Music, open a public playlist or album and choose Share › Copy link.
desktop-import-help-deezer = In Deezer, open a public playlist or album and choose Share › Copy link.
desktop-import-lastfm-placeholder = Last.fm username
desktop-import-lastfm-help = Brings the loved tracks from any public Last.fm profile.
desktop-import-lastfm-key-placeholder = Last.fm API key
desktop-import-lastfm-key-help = Use a free key from last.fm/api (or connect Last.fm in Settings so you don't have to enter it again).
desktop-import-file-button = Choose CSV file
desktop-import-file-help-exportify = From Spotify: export your playlists as CSV with Exportify (exportify.app).
desktop-import-file-help-tmm = From other apps: use TuneMyMusic's “Export to file” or any CSV with title and artist columns.
desktop-import-review-title = What to import
desktop-import-review-subtitle = Review what we read before matching songs in the catalog.
desktop-import-review-multi-subtitle = Choose which playlists to import into your library.
desktop-import-start = { $count ->
    [one] Import 1 song
   *[other] Import { $count } songs
}
desktop-import-done-title = Import complete
desktop-import-done-summary = { $playlists ->
    [one] Imported { $songs } into 1 playlist.
   *[other] Imported { $songs } across { $playlists } playlists.
}
desktop-import-open-playlist = Open playlist
desktop-import-copied = Copied
desktop-import-missed-count = { $count ->
    [one] 1 song wasn't found
   *[other] { $count } songs weren't found
}
desktop-import-imported-label = { $count ->
    [one] song imported
   *[other] songs imported
}
desktop-import-missed-label = not found
desktop-import-missed-hint = They weren't in the catalog. Look for them by hand or copy the list to keep it.
desktop-import-missed-more = and { $count } more
desktop-import-report-title = Your import is done
desktop-import-report-detail = { $songs ->
    [one] 1 song imported
   *[other] { $songs } songs imported
}{ $missed ->
    [0] {""}
    [one] {" · "}1 not found
   *[other] {" · "}{ $missed } not found
}
desktop-import-report-open = See details
desktop-copy-list = Copy the list
desktop-missed-title-short = Not found
desktop-missed-title = Songs that weren't found
desktop-missed-detail = They aren't in the catalog under that name. You can search for them and add them yourself.
desktop-import-picture = Music from other apps arriving in Surco
desktop-import-dismiss = Don't show again
desktop-import-card-title = Import your music from other apps
desktop-import-card-detail = Bring your playlists, songs and artists.
desktop-import-running = Importing your playlist
desktop-import-searching = Finding { $done } of { $of } songs…
desktop-import-reading = Reading the playlist…
desktop-import-wait = You can hide this and keep listening: the playlist shows up in your library when it's done.
desktop-import-hide = Hide
desktop-import-failed = Couldn't import the playlist

## Confirmations
desktop-this-playlist = this playlist
desktop-delete-playlist-title = Delete “{ $name }”?
desktop-delete-playlist-detail = The playlist is removed from your library. The songs aren't touched.
desktop-clear-downloads-title = Delete downloads?
desktop-clear-downloads-detail = You'll no longer have access to what you downloaded on this device.
desktop-clear-queue-title = Clear the queue?
desktop-clear-queue-detail = The songs you added to the queue are removed. What was playing keeps going.
desktop-clear-recent-title = Clear listening history?
desktop-clear-recent-detail = The shortcuts on Home will be empty.
desktop-confirm = Confirm

## News
desktop-news = What's new
desktop-news-detail = The latest releases from the artists you follow.
desktop-news-new = New
desktop-news-earlier = Earlier
desktop-news-empty = Nothing new yet
desktop-news-empty-detail = Follow your favorite artists and we'll let you know here when they release something.

## Sharing
desktop-copy-link = Copy link
desktop-copy-artist-link = Copy artist link
desktop-artist-radio = Go to artist radio
desktop-share-detail = The link opens it in YouTube Music; pasted into Surco's search, it opens here.
desktop-share = Share

## Top bar
desktop-browse = Browse
desktop-show-library = Show Your Library
desktop-hide-library = Hide Your Library
desktop-show-now-playing = Show Now Playing
desktop-home = Home

## Library
desktop-saved-for-you = Saved for you
desktop-playlists = Playlists
desktop-search-library = Search Your Library
desktop-search-in = Search { $place }
desktop-close-search = Close search
desktop-sort-by = Sort by
desktop-sort-added = Recently added
desktop-sort-alphabetical = Alphabetical
desktop-view-as = View as
desktop-view-compact = Compact list
desktop-view-list = Default list
desktop-view-compact-grid = Compact grid
desktop-view-grid = Default grid
desktop-pinned = Pinned
desktop-options-of = Options for { $name }
desktop-pin = Pin to top
desktop-unpin = Unpin
desktop-library-not-found = Couldn't find “{ $query }”. Try spelling it another way.
desktop-library-no-artists = Follow an artist from their page and they'll show up here.
desktop-library-no-albums = Save an album from its page and it'll show up here.

## Home and browsing
desktop-home-empty = Search for something to play
desktop-home-empty-detail = Type a song or an artist above and press Enter.
desktop-listen-again = Listen again
desktop-made-for-you = Made for you
desktop-artists-to-discover = Artists to discover
desktop-favorite-artists = Your favorite artists
desktop-albums-for-you = Albums for you
desktop-because-you-played = Because you listened to “{ $title }”
desktop-your-albums = Your albums
desktop-your-artists = Your artists
desktop-now-playing-view = Now Playing view
desktop-connect-device = Connect to a device
desktop-sleep = Sleep timer
desktop-sleep-minutes = { $minutes } minutes
desktop-sleep-end = End of song
desktop-sleep-off = Turn off timer
desktop-sleep-left = Stops in { $minutes } min
desktop-sleep-at-end = Stops at the end of the song
desktop-recommended-today = Recommended for today
desktop-inspired-recent = Inspired by your recent activity
desktop-for-fans-of = For fans of
desktop-more-of = More by
desktop-news-from-followed = New from the artists you follow
desktop-explore-genres = Explore genres
desktop-forward = Forward
desktop-your-mixes = Your mixes
desktop-mix = Mix
desktop-mix-of = { $artist } Mix
desktop-mix-with = { $artists } and more
desktop-mix-repeat = On repeat
desktop-mix-repeat-detail = What you played most lately
desktop-moment = Your moment
desktop-moment-title = Your { $day } { $part }
desktop-moment-morning = morning
desktop-moment-afternoon = afternoon
desktop-moment-evening = evening
desktop-moment-late = late night
desktop-moment-detail = For right now: { $artists } and more
desktop-day-monday = Monday
desktop-day-tuesday = Tuesday
desktop-day-wednesday = Wednesday
desktop-day-thursday = Thursday
desktop-day-friday = Friday
desktop-day-saturday = Saturday
desktop-day-sunday = Sunday
desktop-search-tile = Search
desktop-forget-search = Remove “{ $query }”
desktop-recent-searches = Recent searches
desktop-browse-all = Browse all

## A track's menu
desktop-add-to-queue = Add to queue
desktop-play-next = Play next
desktop-remove-like = Remove from Liked Songs
desktop-add-to-new-playlist = Add to new playlist
desktop-add-to = Add to
desktop-remove-from-playlist = Remove from this playlist
desktop-go-to-album = Go to album
desktop-go-to-artist = Go to artist
desktop-remove-download = Remove download
desktop-download-offline = Download to listen offline

## Pages
desktop-open-failed = Couldn't open
desktop-song-tap = Click the cover to play it.
desktop-duration = Duration
desktop-columns = Columns
desktop-search-failed = Couldn't search
desktop-see-downloads = See downloads
desktop-try-other-words = Try different words.
desktop-shuffle-on = Turn on shuffle
desktop-smart-shuffle-on = Turn on smart shuffle
desktop-shuffle-off = Turn off shuffle
desktop-search-page = Search this page
desktop-sort-list-order = List order
desktop-sort-button = Sort
desktop-subscribers = { $subscribers } subscribers
desktop-singles = Singles and EPs
desktop-save = Save
desktop-in-library = In Your Library
desktop-download-failed = Couldn't download
desktop-downloads-empty = Nothing downloaded
desktop-downloads-empty-detail = What you download from a song's menu stays here, to listen offline.
desktop-downloads-count = { $count ->
    [one] 1 song on this device
   *[other] { $count } songs on this device
}
desktop-downloads-saving = { $saved } on this device, { $saving } downloading
desktop-liked-empty = You haven't liked anything yet
desktop-liked-empty-detail = The heart in the bottom bar keeps what you like here.

## Settings
desktop-crossfade = Crossfade
desktop-crossfade-off = Off
desktop-crossfade-detail = Blends the end of one song into the start of the next.
desktop-autoplay = Autoplay
desktop-autoplay-detail = When what you're listening to ends, keep playing something similar.
desktop-system-output = System default
desktop-system-output-named = System: { $name }
desktop-output-default = { $name } · default
desktop-output-missing = Saved output unavailable
desktop-output-device = Output device
desktop-output-device-detail = Speakers, headphones or a Bluetooth output.
desktop-outputs-searching = Looking for audio outputs…
desktop-outputs-error = Couldn't check the outputs. { $error }
desktop-outputs-none = No other outputs found. You can keep using the system default.
desktop-outputs-count = { $count ->
    [one] { $count } output available on this device.
   *[other] { $count } outputs available on this device.
}
desktop-refresh-outputs = Refresh outputs
desktop-connections = Connections and devices
desktop-connections-footer = Pair your headphones or speakers in the system's Bluetooth settings. Then refresh the outputs and choose them above.
desktop-audio-output = Audio output
desktop-catalog = Music catalog
desktop-catalog-detail = Where you search and where artists and albums come from. Audio always comes from YouTube.
desktop-quality-up-to = Up to { $kbps } kbps
desktop-quality = Quality
desktop-normalize = Normalize volume
desktop-normalize-detail = Turns louder songs down so they all play at the same level.
desktop-mono = Mono audio
desktop-mono-detail = Both speakers play the same thing.
desktop-quality-footer = Quality changes from the next song.
desktop-display = Display
desktop-show-library-setting = Show library
desktop-show-library-detail = Your playlists, artists and albums in the left panel.
desktop-show-now-playing-detail = The cover, lyrics and artist in the right panel.
desktop-clips = Play videos automatically
desktop-clips-detail = Replace the cover with the song's video when Now Playing is visible.
desktop-npv-on-play = Show the now-playing panel on click of play
desktop-settings-search = Search in Settings
desktop-compact-library = Use compact library layout
desktop-canvas-detail = Short, looping visuals when a song is playing.
desktop-reduce-motion = Reduce motion
desktop-reduce-motion-detail = Changes happen at once, without animations.
desktop-sort = Sort
desktop-sort-recent = Recent
desktop-view = View
desktop-import-settings = Import music from other apps
desktop-import-settings-detail = Playlists from Spotify, Apple Music, YouTube Music and Deezer, Last.fm loves or a CSV file.
desktop-about = About
desktop-version = Version
desktop-licenses = Third-party licenses
desktop-licenses-detail = Audio engine adapted from zuno (Apache-2.0). Track card after Spell UI (MIT). Icons from Lucide (ISC) and Bootstrap Icons (MIT). Catalog via ytmapi-rs (MIT).
desktop-storage = Storage and privacy
desktop-delete-downloads = Delete all downloads
desktop-clear-recent = Clear recently opened
desktop-clear-recent-settings-detail = Albums and artists on Home

## What plays
desktop-hide-panel = Hide this panel
desktop-lyrics-eyebrow = LYRICS
desktop-show-lyrics = Show lyrics
desktop-open-queue = Open queue
desktop-next-eyebrow = NEXT UP
desktop-about-artist = About the artist
desktop-show-cover = Show cover
desktop-show-video = Show video
desktop-exit-fullscreen = Exit full screen (Esc)
desktop-song-video = Song video
desktop-song-audio = Switch to audio
desktop-exit-cinema = Exit cinema
desktop-fullscreen = Full screen
desktop-up-next = Up next
desktop-queue-detail = The queue, in its real order
desktop-now-playing = Now playing
desktop-nothing-yet = Nothing yet
desktop-nothing-playing = Nothing playing
desktop-nothing-playing-detail = Pick a song and it shows up here.
desktop-lyrics-nothing-detail = Pick a song and its lyrics show up here.
desktop-lyrics-missing = Lyrics unavailable
desktop-lyrics-missing-detail = The service doesn't have this song's lyrics yet.
desktop-search-again = Search again
desktop-lyrics-failed = Couldn't load the lyrics
desktop-lyrics-unsynced = Unsynced lyrics · { $source }
desktop-recommended = Recommended
desktop-remove-from-queue = Remove from queue
desktop-next-up = Next up
desktop-in-queue = In queue
desktop-queue-empty = Nothing in the queue
desktop-queue-empty-detail = Pick a song and what comes next shows up here.
desktop-previous = Previous
desktop-next = Next
desktop-repeat = Repeat
desktop-lyrics = Lyrics
desktop-lyrics-expand = Expand player
desktop-lyrics-restore = Show side panels
desktop-lyrics-resume = Back to current line
desktop-queue = Queue
desktop-mute = Mute
desktop-unmute = Unmute

## Equalizer
desktop-equalizer-custom = Custom
desktop-equalizer-gain = Gain
desktop-equalizer-preamp = Preamp
desktop-equalizer-reset = Reset

## Profile
desktop-profile = Profile
desktop-profile-playlists = { $count ->
    [one] 1 playlist
   *[other] { $count } playlists
}
desktop-profile-following = { $count ->
    [one] 1 artist followed
   *[other] { $count } artists followed
}
desktop-profile-liked = { $count ->
    [one] 1 liked song
   *[other] { $count } liked songs
}
desktop-profile-only-you = Only visible to you
desktop-top-artists = Top artists
desktop-top-tracks = Top tracks
desktop-your-playlists = Your playlists
desktop-profile-details = Profile details
desktop-profile-details-detail = Your name and photo stay on this computer.
desktop-profile-name = Name
desktop-profile-edit = Change the name
desktop-choose-photo = Choose photo
desktop-remove-photo = Remove photo
desktop-add-to-playlist = Add to playlist
desktop-profile-top-artists = Top artists this month
desktop-profile-top-tracks = Top tracks this month
desktop-profile-public-playlists = Public Playlists
desktop-profile-following-section = Following
desktop-profile-by = By { $name }
desktop-profile-public-count = { $count ->
    [one] 1 Public Playlist
   *[other] { $count } Public Playlists
}
desktop-profile-following-count = { $count } Following
desktop-profile-edit-menu = Edit profile
desktop-replay = Wrapped
desktop-profile-name-placeholder = Add a display name
desktop-profile-name-required = Display name is required.

## Handing the account over
desktop-handoff = Move to another device
desktop-handoff-detail = Your data lives on this device. Move it to your phone or computer on the same network, with a code or its QR.
desktop-handoff-send = Send
desktop-handoff-receive = Receive
desktop-handoff-starting = Getting ready…
desktop-handoff-phone-detail = Scan the QR with the phone's camera and open it in Surco.
desktop-handoff-computer-detail = On the other device, in Settings › Move to another device › Receive, type:
desktop-handoff-copy = Copy code
desktop-handoff-with-phone = With a phone
desktop-handoff-scan-detail = Scan the code with its camera.
desktop-handoff-with-computer = On a computer, type
desktop-handoff-copy-short = Copy
desktop-handoff-waiting = Waiting for the other device…
desktop-handoff-what = What goes
desktop-handoff-profile = Profile
desktop-handoff-library = Library
desktop-handoff-library-detail = Artists you follow and saved albums
desktop-handoff-settings-detail = Playback, quality, display and language
desktop-handoff-history = What you played
desktop-handoff-history-detail = What Home uses to recommend
desktop-handoff-profile-detail = Your name and photo
desktop-handoff-playlists-detail = Your playlists and folders
desktop-handoff-liked-detail = The songs you like
desktop-handoff-equalizer-detail = Your equalizer settings
desktop-handoff-receive-detail = Type the code the other device shows under Send.
desktop-handoff-receive-code = XXXX-XXXX-XXXX
desktop-handoff-look = Look
desktop-handoff-or-type = or type the code
desktop-handoff-fetching = Bringing the account…
desktop-handoff-bringing = Bringing your data…
desktop-handoff-bringing-detail = Keep both devices open and on the same network.
desktop-handoff-came = What to bring
desktop-handoff-replace-detail = What you bring replaces what is here in those parts; the rest stays as it is.
desktop-handoff-take = Bring
desktop-handoff-about = Your data to your phone or another computer, with a code or a QR.
desktop-import-step-open = Open the playlist or album in { $app }.
desktop-import-step-copy-spotify = Tap ⋯ › Share › Copy link.
desktop-import-step-copy-apple = Tap ⋯ › Share › Copy.
desktop-import-step-copy-youtube = Tap ⋯ › Share › Copy link.
desktop-import-step-paste = Paste it below.
desktop-profile-following-title = Artists you follow
desktop-profile-first-playlist = Create your first playlist
desktop-profile-first-playlist-detail = It's easy, we'll help you. Or bring the ones you have in another app.
desktop-handoff-push-title = Is your phone showing a code?
desktop-handoff-push-detail = Type it here and this computer sends it your data.
desktop-handoff-push = Send
desktop-handoff-pushing = Sending…
desktop-handoff-pushed = Done: your data is on the other device.
desktop-handoff-step-network = Connect the other device to the same Wi-Fi.
desktop-loudness = Volume level
desktop-loudness-detail = Adjust the volume for your environment. Loud may diminish audio quality.
desktop-loudness-quiet = Quiet
desktop-loudness-normal = Normal
desktop-loudness-loud = Loud
desktop-track-notifications = Show desktop notifications when the song changes
desktop-startup-window = Startup and window behaviour
desktop-autostart = Open Surco automatically after you log into the computer
desktop-autostart-off = No
desktop-autostart-minimized = Minimized
desktop-autostart-normal = Yes
desktop-close-minimizes = Close button should minimize the Surco window
desktop-news-subtitle = The latest releases from artists you follow.
desktop-news-empty-title = We don't have any updates for you yet
desktop-news-filter-music = Music
desktop-activity = Listen together activity
desktop-sort-recents = Recents
desktop-library-collapse = Collapse Your Library
desktop-library-expand = Expand Your Library
desktop-clear-filters = Clear filters
desktop-import-card-cta = Import library

## Library: create menu, playlist and folder actions, dialogs
desktop-lib-playlist-name = My Playlist #{ $number }
desktop-lib-mixed-name = My Mixed Playlist #{ $number }
desktop-lib-folder-new = New Folder
desktop-lib-create-playlist = Playlist
desktop-lib-create-playlist-detail = Create a playlist with songs or episodes
desktop-lib-create-mixed = Mixed Playlist
desktop-lib-create-mixed-detail = Mix songs with smooth transitions
desktop-lib-beta = Beta
desktop-lib-create-blend = Blend
desktop-lib-create-blend-detail = Combine your friends' tastes into a playlist
desktop-lib-create-folder = Folder
desktop-lib-create-folder-detail = Organize your playlists
desktop-lib-add-queue = Add to queue
desktop-lib-add-profile = Add to profile
desktop-lib-remove-profile = Remove from profile
desktop-lib-edit-details = Edit details
desktop-lib-delete = Delete
desktop-lib-download = Download
desktop-lib-remove-download = Remove download
desktop-lib-create-playlist-action = Create playlist
desktop-lib-create-folder-action = Create folder
desktop-lib-make-private = Make private
desktop-lib-make-public = Make public
desktop-lib-invite = Invite collaborators
desktop-lib-exclude-taste = Exclude from your taste profile
desktop-lib-include-taste = Include in your taste profile
desktop-lib-move-folder = Move to folder
desktop-lib-find-folder = Find a folder
desktop-lib-add-other = Add to other playlist
desktop-lib-pin = Pin playlist
desktop-lib-unpin = Unpin playlist
desktop-lib-share = Share
desktop-lib-copy-link = Copy link to playlist
desktop-lib-delete-title = Delete from Your Library?
desktop-lib-delete-body = This will delete { $name } from Your Library.
desktop-lib-cancel = Cancel
desktop-lib-name = Name
desktop-lib-name-placeholder = Add a name
desktop-lib-description = Description
desktop-lib-description-placeholder = Add an optional description
desktop-lib-save = Save
desktop-lib-name-required = Playlist name is required.
desktop-lib-description-breaks = Line breaks aren't supported in the description.
desktop-lib-change-photo = Change photo
desktop-lib-remove-photo = Remove photo
desktop-lib-folder = Folder
desktop-lib-folder-subtitle = Folder • { $count ->
    [one] 1 playlist
   *[other] { $count } playlists
}
desktop-lib-remove-folder = Remove from folder
desktop-lib-find-playlist = Find a playlist
desktop-lib-rename = Rename
## Playlist page
desktop-playlist-public = Public Playlist
desktop-playlist-private = Private Playlist
desktop-playlist-songs = { $count ->
    [one] 1 song
   *[other] { $count } songs
}
desktop-select-count = { $count ->
    [one] 1 song selected
   *[other] { $count } songs selected
}
desktop-playlist-time = { $hours } hr { $minutes } min
desktop-playlist-minutes = { $minutes } min
desktop-playlist-meta = { $songs }, { $time }
desktop-playlist-details = Name & details
desktop-sort-custom = Custom order
desktop-date-added = Date added
desktop-added-days-ago = { $days ->
    [one] 1 day ago
   *[other] { $days } days ago
}
desktop-added-date = { $month } { $day }, { $year }
desktop-find-title = Let's find something for your playlist
desktop-find-placeholder = Search for songs or episodes
desktop-month-1 = January
desktop-month-2 = February
desktop-month-3 = March
desktop-month-4 = April
desktop-month-5 = May
desktop-month-6 = June
desktop-month-7 = July
desktop-month-8 = August
desktop-month-9 = September
desktop-month-10 = October
desktop-month-11 = November
desktop-month-12 = December
desktop-related-videos = Related music videos
desktop-your-updates = Your Updates
desktop-caught-up = You're all caught up
desktop-caught-up-detail = Watch this space for new Surco versions and what they bring.
