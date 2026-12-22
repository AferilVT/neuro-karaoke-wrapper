package com.soul.neurokaraoke

import com.soul.neurokaraoke.data.api.NeuroKaraokeApi
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SimilarSongsApiTest {

    private val sample = """
      {
        "id": "seed-id",
        "title": "Seed Song",
        "similarSongs": [
          {
            "id": "sim-1",
            "title": "Similar One",
            "absolutePath": "audio/FEX%20-%20Similar%20One%20%28Evil.v1%29.mp3",
            "duration": 243,
            "coverArtists": ["Evil"],
            "originalArtists": ["FEX"],
            "coverArt": null
          },
          {
            "id": "",
            "title": "Missing id"
          }
        ]
      }
    """.trimIndent()

    @Test
    fun parses_similar_songs_in_catalog_shape() {
        val songs = NeuroKaraokeApi().parseSimilarSongsResponse(sample)
        assertEquals(1, songs.size)
        val entry = songs[0]
        assertEquals("sim-1", entry.id)
        assertEquals("Similar One", entry.apiSong.title)
        assertEquals("FEX", entry.apiSong.originalArtists)
        assertEquals("Evil", entry.apiSong.coverArtists)
        assertEquals(
            "https://storage.neurokaraoke.com/audio/FEX%20-%20Similar%20One%20%28Evil.v1%29.mp3",
            entry.apiSong.audioUrl
        )
        assertEquals(243, entry.durationSeconds)
    }

    @Test
    fun missing_similar_songs_array_returns_empty() {
        assertTrue(NeuroKaraokeApi().parseSimilarSongsResponse("""{"id":"seed","title":"Seed"}""").isEmpty())
    }
}
