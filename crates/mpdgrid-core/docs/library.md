# `crates/core/src/library.rs`

The album library: one `Album` per folder of the MPD database, how to sort and search them.

## Building (`album`)
The backend (`backend/mpd.md`) gives each folder's files, their total length and the first song, whose tags name the album: Album (else the folder name), AlbumArtist (else Artist), the year from Date, and the last-modified
time (used for "New"). The album also keeps `tags`, the first song's tags that describe the album and not one track
(genre, composer, label, ...), for the options pane. The cover is the best image in the folder (`find_cover`: `cover`, `folder`, `front` or `album`
first, else any jpg/png), else the first track's embedded art.

Consequence: albums are folders. A multi-disc album in `CD1`/`CD2` folders is two albums; a folder of loose songs is one.

## Sorting (`Sort`)
`Artist` (then year, then title), `Title`, `Year`, `Added` (shown as "New", newest first), `Random` (a hash of a seed, so
the order stays put until it is picked again). `apply(list, reverse, seed)` sorts and then reverses. Each has a letter
(`a`, `t`, `y`, `n`, `r`) for the sort list.

## Searching
`fuzzy(items, query)` (`deskkit_core::search::fuzzy`) returns the indices of the items that match, best first, using `nucleo-matcher` (smart case; several
words are separate patterns). Both pages call it through `Prompt::matches`; an album is matched
against its `search` text, "artist title year".

## Helpers
`seed()` and `shuffled(seed, item)` give both pages their random order.
`cover_of(albums, track)` is a song's cover: its album's, else its own embedded art.
