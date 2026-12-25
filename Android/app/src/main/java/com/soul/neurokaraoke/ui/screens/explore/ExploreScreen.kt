package com.soul.neurokaraoke.ui.screens.explore

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Sort
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.soul.neurokaraoke.data.api.ApiPublicPlaylist
import com.soul.neurokaraoke.data.api.NeuroKaraokeApi
import com.soul.neurokaraoke.data.model.Playlist
import com.soul.neurokaraoke.ui.components.AppDropdownMenu
import com.soul.neurokaraoke.ui.components.AppDropdownMenuItem
import com.soul.neurokaraoke.ui.components.Pagination
import com.soul.neurokaraoke.ui.components.PlaylistCard
import com.soul.neurokaraoke.ui.components.SearchBar
import androidx.compose.ui.res.stringResource
import com.soul.neurokaraoke.R

private const val PAGE_SIZE = 20

enum class ExploreSort(val labelRes: Int) {
    NEWEST(R.string.explore_sort_newest),
    OLDEST(R.string.explore_sort_oldest),
    PLAYS_HIGH(R.string.explore_sort_plays_high),
    PLAYS_LOW(R.string.explore_sort_plays_low)
}

@Composable
fun ExploreScreen(
    onPlaylistClick: (String) -> Unit,
    modifier: Modifier = Modifier
) {
    var searchQuery by remember { mutableStateOf("") }
    var playlists by remember { mutableStateOf<List<Playlist>>(emptyList()) }
    var isLoading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var currentPage by remember { mutableIntStateOf(1) }
    var currentSort by remember { mutableStateOf(ExploreSort.NEWEST) }
    var showSortMenu by remember { mutableStateOf(false) }

    val api = remember { NeuroKaraokeApi() }

    // Reset page when search changes
    LaunchedEffect(searchQuery) {
        currentPage = 1
    }

    // Fetch public playlists on first load
    LaunchedEffect(Unit) {
        isLoading = true
        error = null
        api.fetchPublicPlaylists().fold(
            onSuccess = { apiPlaylists ->
                playlists = apiPlaylists.map { it.toPlaylist() }
                isLoading = false
            },
            onFailure = { e ->
                error = e.message ?: "Failed to load playlists"
                isLoading = false
            }
        )
    }

    val filteredPlaylists by remember(searchQuery, playlists, currentSort) {
        derivedStateOf {
            val filtered = if (searchQuery.isBlank()) {
                playlists
            } else {
                playlists.filter { playlist ->
                    playlist.title.contains(searchQuery, ignoreCase = true) ||
                    playlist.description.contains(searchQuery, ignoreCase = true)
                }
            }

            when (currentSort) {
                ExploreSort.NEWEST -> filtered.sortedByDescending { it.updatedAt }
                ExploreSort.OLDEST -> filtered.sortedBy { it.updatedAt }
                ExploreSort.PLAYS_HIGH -> filtered.sortedByDescending { it.playCount }
                ExploreSort.PLAYS_LOW -> filtered.sortedBy { it.playCount }
            }
        }
    }

    val paginatedPlaylists by remember(filteredPlaylists, currentPage) {
        derivedStateOf {
            val startIndex = (currentPage - 1) * PAGE_SIZE
            val endIndex = minOf(startIndex + PAGE_SIZE, filteredPlaylists.size)
            if (startIndex < filteredPlaylists.size) {
                filteredPlaylists.subList(startIndex, endIndex)
            } else {
                emptyList()
            }
        }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .padding(horizontal = 16.dp)
    ) {
        Spacer(modifier = Modifier.height(8.dp))

        Text(
            text = stringResource(R.string.explore_header_title),
            style = MaterialTheme.typography.headlineMedium,
            fontWeight = FontWeight.Bold,
            color = MaterialTheme.colorScheme.primary
        )

        Spacer(modifier = Modifier.height(4.dp))

        Text(
            text = stringResource(R.string.explore_header_subtitle),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )

        Spacer(modifier = Modifier.height(16.dp))

        SearchBar(
            query = searchQuery,
            onQueryChange = { searchQuery = it },
            placeholder = stringResource(R.string.explore_search_placeholder)
        )

        Spacer(modifier = Modifier.height(12.dp))

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically
        ) {
            Box {
                IconButton(onClick = { showSortMenu = true }) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Filled.Sort,
                        contentDescription = "Sort",
                        tint = MaterialTheme.colorScheme.primary
                    )
                }
                AppDropdownMenu(
                    expanded = showSortMenu,
                    onDismissRequest = { showSortMenu = false }
                ) {
                    ExploreSort.entries.forEach { sort ->
                        AppDropdownMenuItem(
                            text = stringResource(sort.labelRes),
                            onClick = {
                                currentSort = sort
                                showSortMenu = false
                            },
                            trailingIcon = if (sort == currentSort) Icons.Default.Check else null
                        )
                    }
                }
            }

            // Pagination
            if (!isLoading && filteredPlaylists.isNotEmpty()) {
                Pagination(
                    currentPage = currentPage,
                    totalItems = filteredPlaylists.size,
                    pageSize = PAGE_SIZE,
                    onPageChange = { currentPage = it }
                )
            }
        }

        Spacer(modifier = Modifier.height(8.dp))

        when {
            isLoading -> {
                Box(
                    modifier = Modifier.fillMaxSize(),
                    contentAlignment = Alignment.Center
                ) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        CircularProgressIndicator(color = MaterialTheme.colorScheme.primary)
                        Spacer(modifier = Modifier.height(16.dp))
                        Text(
                            text = stringResource(R.string.explore_status_loading),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }
            }
            error != null -> {
                Box(
                    modifier = Modifier.fillMaxSize(),
                    contentAlignment = Alignment.Center
                ) {
                    Text(
                        text = error ?: "Unknown error",
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.error
                    )
                }
            }
            filteredPlaylists.isEmpty() -> {
                Box(
                    modifier = Modifier.fillMaxSize(),
                    contentAlignment = Alignment.Center
                ) {
                    Text(
                        text = if (searchQuery.isNotBlank()) stringResource(R.string.explore_empty_no_match) else stringResource(R.string.explore_empty_no_playlists),
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
            }
            else -> {
                LazyVerticalGrid(
                    columns = GridCells.Fixed(2),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                    contentPadding = PaddingValues(bottom = 100.dp)
                ) {
                    items(paginatedPlaylists, key = { it.id }) { playlist ->
                        PlaylistCard(
                            playlist = playlist,
                            onClick = { onPlaylistClick(playlist.id) }
                        )
                    }
                }
            }
        }
    }
}

private fun ApiPublicPlaylist.toPlaylist(): Playlist {
    // Use mosaic covers for preview, or cover URL
    val previewCovers = mosaicCovers.ifEmpty {
        coverUrl?.let { listOf(it) } ?: emptyList()
    }

    return Playlist(
        id = id,
        title = name,
        description = createdBy?.let { "by $it" } ?: "",
        coverUrl = coverUrl ?: "",
        previewCovers = previewCovers,
        songCount = songCount,
        updatedAt = updatedAt ?: 0L,
        playCount = playCount
    )
}
