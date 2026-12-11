### App interface.

status-play-unavailable = “{ $title }” is unavailable to the anonymous player.
status-age-restricted = it's age-restricted
status-songs = { $count ->
    [one] { $count } song
   *[other] { $count } songs
}
status-subscribers = { $count ->
    [one] { $shown } subscriber
   *[other] { $shown } subscribers
}
status-resumed-at = Picking up where you left off, at { $time }
