package io.github.asteng88.bindery.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.asteng88.bindery.BuildConfig
import io.github.asteng88.bindery.R
import io.github.asteng88.bindery.core.MergeOptionsDto
import io.github.asteng88.bindery.core.PreviewResponse
import io.github.asteng88.bindery.ui.theme.BinderyThemeMode

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BinderyScreen(
    state: BinderyUiState,
    onPickBackups: () -> Unit,
    onMoveUp: (Int) -> Unit,
    onMoveDown: (Int) -> Unit,
    onRemove: (Int) -> Unit,
    onClearAll: () -> Unit,
    onUpdateOptions: ((MergeOptionsDto) -> MergeOptionsDto) -> Unit,
    onSaveBackup: (String) -> Unit,
    onShareBackup: () -> Unit,
    onSetTheme: (BinderyThemeMode) -> Unit,
    onDismissMessage: () -> Unit
) {
    var showSettingsModal by remember { mutableStateOf(false) }
    var activeTab by remember { mutableIntStateOf(0) }
    var noteQuery by remember { mutableStateOf("") }
    val snackbarHostState = remember { SnackbarHostState() }

    LaunchedEffect(state.statusMessage, state.errorMessage) {
        val msg = state.errorMessage ?: state.statusMessage
        if (msg != null) {
            snackbarHostState.showSnackbar(msg)
            onDismissMessage()
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Image(
                            painter = painterResource(id = R.drawable.ic_bindery),
                            contentDescription = "Bindery",
                            modifier = Modifier
                                .size(34.dp)
                                .clip(RoundedCornerShape(8.dp))
                        )
                        Spacer(Modifier.width(10.dp))
                        Column {
                            Text("Bindery", fontWeight = FontWeight.Bold)
                            val targetVer = state.preview?.targetSchemaVersion ?: 16
                            Text(
                                "JW Library Backup Merger · Schema v$targetVer",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                    }
                },
                actions = {
                    IconButton(onClick = { showSettingsModal = true }) {
                        Icon(Icons.Default.Settings, contentDescription = "Settings & Legal")
                    }
                }
            )
        },
        snackbarHost = { SnackbarHost(snackbarHostState) }
    ) { padding ->
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
        ) {
            val isWide = maxWidth >= 720.dp

            if (state.backups.isEmpty() && !state.isLoading) {
                EmptyWelcomeView(onPickBackups = onPickBackups)
            } else if (isWide) {
                // Two-pane adaptive layout for unfolded Pixel Fold / Tablets
                Row(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(horizontal = 16.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.spacedBy(16.dp)
                ) {
                    Column(
                        modifier = Modifier
                            .weight(1.45f)
                            .fillMaxHeight()
                            .verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(12.dp)
                    ) {
                        BackupsCard(
                            backups = state.backups,
                            targetSchema = state.preview?.targetSchemaVersion ?: 16,
                            isLoading = state.isLoading,
                            onPickBackups = onPickBackups,
                            onMoveUp = onMoveUp,
                            onMoveDown = onMoveDown,
                            onRemove = onRemove,
                            onClearAll = onClearAll
                        )
                        state.preview?.let { preview ->
                            PreviewCard(
                                preview = preview,
                                activeTab = activeTab,
                                onSelectTab = { activeTab = it },
                                noteQuery = noteQuery,
                                onNoteQueryChange = { noteQuery = it }
                            )
                        }
                    }

                    Column(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxHeight()
                            .verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(12.dp)
                    ) {
                        OptionsAndExportCard(
                            state = state,
                            onUpdateOptions = onUpdateOptions,
                            onSaveBackup = onSaveBackup,
                            onShareBackup = onShareBackup
                        )
                    }
                }
            } else {
                // Compact phone single-column layout
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    BackupsCard(
                        backups = state.backups,
                        targetSchema = state.preview?.targetSchemaVersion ?: 16,
                        isLoading = state.isLoading,
                        onPickBackups = onPickBackups,
                        onMoveUp = onMoveUp,
                        onMoveDown = onMoveDown,
                        onRemove = onRemove,
                        onClearAll = onClearAll
                    )
                    state.preview?.let { preview ->
                        PreviewCard(
                            preview = preview,
                            activeTab = activeTab,
                            onSelectTab = { activeTab = it },
                            noteQuery = noteQuery,
                            onNoteQueryChange = { noteQuery = it }
                        )
                    }
                    OptionsAndExportCard(
                        state = state,
                        onUpdateOptions = onUpdateOptions,
                        onSaveBackup = onSaveBackup,
                        onShareBackup = onShareBackup
                    )
                    Spacer(Modifier.height(16.dp))
                }
            }
        }
    }

    if (showSettingsModal) {
        SettingsAndLegalDialog(
            currentTheme = state.themeMode,
            onSelectTheme = onSetTheme,
            onDismiss = { showSettingsModal = false }
        )
    }
}

@Composable
private fun EmptyWelcomeView(onPickBackups: () -> Unit) {
    Box(
        modifier = Modifier
            .fillMaxSize()
            .padding(24.dp),
        contentAlignment = Alignment.Center
    ) {
        ElevatedCard(
            modifier = Modifier.widthIn(max = 460.dp),
            shape = RoundedCornerShape(20.dp)
        ) {
            Column(
                modifier = Modifier.padding(28.dp),
                horizontalAlignment = Alignment.CenterHorizontally
            ) {
                Image(
                    painter = painterResource(id = R.drawable.ic_bindery),
                    contentDescription = "Bindery",
                    modifier = Modifier
                        .size(72.dp)
                        .clip(RoundedCornerShape(16.dp))
                )
                Spacer(Modifier.height(16.dp))
                Text(
                    "Merge JW Library Backups",
                    style = MaterialTheme.typography.headlineSmall,
                    fontWeight = FontWeight.Bold
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    "Select two or more .jwlibrary files — or share them directly from JW Library or Google Drive into Bindery. Older versions are upgraded automatically.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
                Spacer(Modifier.height(20.dp))
                Button(
                    onClick = onPickBackups,
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Icon(Icons.Default.Add, contentDescription = null)
                    Spacer(Modifier.width(8.dp))
                    Text("Add .jwlibrary Backups")
                }
            }
        }
    }
}

@Composable
private fun BackupsCard(
    backups: List<LoadedBackup>,
    targetSchema: Int,
    isLoading: Boolean,
    onPickBackups: () -> Unit,
    onMoveUp: (Int) -> Unit,
    onMoveDown: (Int) -> Unit,
    onRemove: (Int) -> Unit,
    onClearAll: () -> Unit
) {
    ElevatedCard(shape = RoundedCornerShape(16.dp)) {
        Column(modifier = Modifier.padding(14.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text(
                    "Source Backups (${backups.size})",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold
                )
                Row {
                    TextButton(onClick = onClearAll) { Text("Clear") }
                    FilledTonalButton(onClick = onPickBackups) {
                        Icon(Icons.Default.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(4.dp))
                        Text("Add")
                    }
                }
            }
            if (isLoading) {
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth().padding(vertical = 6.dp))
            }
            Spacer(Modifier.height(6.dp))
            backups.forEachIndexed { idx, item ->
                val ver = item.info.schemaVersion
                val s = item.info.stats
                Surface(
                    shape = RoundedCornerShape(12.dp),
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 4.dp)
                ) {
                    Row(
                        modifier = Modifier.padding(12.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Text(
                                    "${idx + 1}. ${item.info.deviceName}",
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f, fill = false)
                                )
                                Spacer(Modifier.width(8.dp))
                                val badge = when {
                                    ver == targetSchema && ver > 16 -> "v$ver · Adopted"
                                    ver == targetSchema -> "v$ver · Latest"
                                    else -> "v$ver → v$targetSchema"
                                }
                                AssistChip(
                                    onClick = {},
                                    label = { Text(badge, style = MaterialTheme.typography.labelSmall) },
                                    modifier = Modifier.height(24.dp)
                                )
                            }
                            Text(
                                item.displayName,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis
                            )
                            Text(
                                "${s.notes} Notes · ${s.highlights} Highlights · ${s.bookmarks} Bookmarks · ${s.tags} Tags",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurface
                            )
                        }
                        if (idx > 0) {
                            IconButton(onClick = { onMoveUp(idx) }) {
                                Icon(Icons.Default.KeyboardArrowUp, contentDescription = "Move up")
                            }
                        }
                        if (idx < backups.lastIndex) {
                            IconButton(onClick = { onMoveDown(idx) }) {
                                Icon(Icons.Default.KeyboardArrowDown, contentDescription = "Move down")
                            }
                        }
                        IconButton(onClick = { onRemove(idx) }) {
                            Icon(Icons.Default.Close, contentDescription = "Remove")
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun PreviewCard(
    preview: PreviewResponse,
    activeTab: Int,
    onSelectTab: (Int) -> Unit,
    noteQuery: String,
    onNoteQueryChange: (String) -> Unit
) {
    ElevatedCard(shape = RoundedCornerShape(16.dp)) {
        Column(modifier = Modifier.padding(14.dp)) {
            Text(
                "Unified Merge Preview",
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold
            )
            Spacer(Modifier.height(8.dp))
            TabRow(selectedTabIndex = activeTab) {
                Tab(selected = activeTab == 0, onClick = { onSelectTab(0) }, text = { Text("Overview") })
                Tab(selected = activeTab == 1, onClick = { onSelectTab(1) }, text = { Text("Notes") })
                Tab(
                    selected = activeTab == 2,
                    onClick = { onSelectTab(2) },
                    text = { Text("Conflicts (${preview.conflicts.size})") }
                )
            }
            Spacer(Modifier.height(10.dp))

            when (activeTab) {
                0 -> {
                    val s = preview.outputStats
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            MetricTile("Notes", s.notes, preview.deduplicatedNotes, Modifier.weight(1f))
                            MetricTile("Highlights", s.highlights, preview.deduplicatedHighlights, Modifier.weight(1f))
                            MetricTile("Bookmarks", s.bookmarks, preview.deduplicatedBookmarks, Modifier.weight(1f))
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            MetricTile("Tags", s.tags, preview.deduplicatedTags, Modifier.weight(1f))
                            MetricTile("Locations", s.locations, preview.deduplicatedLocations, Modifier.weight(1f))
                            MetricTile("Playlists", s.playlists, 0, Modifier.weight(1f))
                        }
                        preview.adoptedFutureSchema?.let { adopted ->
                            Surface(
                                color = MaterialTheme.colorScheme.secondaryContainer,
                                shape = RoundedCornerShape(10.dp),
                                modifier = Modifier.fillMaxWidth()
                            ) {
                                Text(
                                    adopted,
                                    style = MaterialTheme.typography.bodySmall,
                                    modifier = Modifier.padding(10.dp)
                                )
                            }
                        }
                    }
                }
                1 -> {
                    OutlinedTextField(
                        value = noteQuery,
                        onValueChange = onNoteQueryChange,
                        label = { Text("Search Notes") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth()
                    )
                    Spacer(Modifier.height(8.dp))
                    val q = noteQuery.lowercase()
                    val filtered = remember(preview.notes, q) {
                        preview.notes.filter {
                            q.isEmpty() || it.title.lowercase().contains(q) || it.content.lowercase().contains(q)
                        }.take(80)
                    }
                    LazyColumn(
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(max = 280.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        items(filtered) { note ->
                            Surface(
                                shape = RoundedCornerShape(10.dp),
                                color = MaterialTheme.colorScheme.surfaceVariant,
                                modifier = Modifier.fillMaxWidth()
                            ) {
                                Column(modifier = Modifier.padding(10.dp)) {
                                    Text(note.title, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    if (note.content.isNotBlank()) {
                                        Text(
                                            note.content.replace('\n', ' '),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            maxLines = 2,
                                            overflow = TextOverflow.Ellipsis
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
                else -> {
                    if (preview.conflicts.isEmpty()) {
                        Text(
                            "Zero conflicts detected! All overlapping items are identical or cleanly additive.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.tertiary
                        )
                    } else {
                        preview.conflicts.forEach { c ->
                            Surface(
                                shape = RoundedCornerShape(10.dp),
                                color = MaterialTheme.colorScheme.surfaceVariant,
                                modifier = Modifier.fillMaxWidth().padding(vertical = 3.dp)
                            ) {
                                Column(modifier = Modifier.padding(10.dp)) {
                                    Text("${c.kind}: ${c.identifier}", fontWeight = FontWeight.SemiBold)
                                    Text(c.resolution, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary)
                                    Text(c.detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun MetricTile(label: String, value: Int, deduped: Int, modifier: Modifier = Modifier) {
    Surface(
        shape = RoundedCornerShape(12.dp),
        color = MaterialTheme.colorScheme.surfaceVariant,
        modifier = modifier
    ) {
        Column(modifier = Modifier.padding(10.dp)) {
            Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(
                value.toString(),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.Bold,
                color = MaterialTheme.colorScheme.primary
            )
            Text(
                if (deduped > 0) "$deduped merged" else "unified",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
    }
}

@Composable
private fun OptionsAndExportCard(
    state: BinderyUiState,
    onUpdateOptions: ((MergeOptionsDto) -> MergeOptionsDto) -> Unit,
    onSaveBackup: (String) -> Unit,
    onShareBackup: () -> Unit
) {
    val opts = state.options
    ElevatedCard(shape = RoundedCornerShape(16.dp)) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Conflict Resolution", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf("newest" to "Newest", "keep_both" to "Keep Both", "order" to "List Order").forEach { (id, lbl) ->
                    FilterChip(
                        selected = opts.conflictPolicy == id,
                        onClick = { onUpdateOptions { it.copy(conflictPolicy = id) } },
                        label = { Text(lbl) }
                    )
                }
            }

            HorizontalDivider(modifier = Modifier.padding(vertical = 4.dp))
            Text("Include in Unified Backup", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)

            OptionSwitch("Notes", opts.includeNotes) { v -> onUpdateOptions { it.copy(includeNotes = v) } }
            OptionSwitch("Highlights (UserMarks)", opts.includeHighlights) { v -> onUpdateOptions { it.copy(includeHighlights = v) } }
            OptionSwitch("Bookmarks", opts.includeBookmarks) { v -> onUpdateOptions { it.copy(includeBookmarks = v) } }
            OptionSwitch("Tags & Categories", opts.includeTags) { v -> onUpdateOptions { it.copy(includeTags = v) } }
            OptionSwitch("Playlists & Media", opts.includePlaylists) { v -> onUpdateOptions { it.copy(includePlaylists = v) } }
            OptionSwitch("Study Input Fields", opts.includeInputFields) { v -> onUpdateOptions { it.copy(includeInputFields = v) } }

            OutlinedTextField(
                value = opts.outputDeviceName,
                onValueChange = { v -> onUpdateOptions { it.copy(outputDeviceName = v) } },
                label = { Text("Device Name in Manifest") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth()
            )

            Spacer(Modifier.height(4.dp))
            val canExport = state.backups.isNotEmpty() && !state.isExporting && !state.isLoading
            val suggested = state.preview?.defaultOutputFileName ?: "UserdataBackup_Bindery.jwlibrary"

            Button(
                onClick = onShareBackup,
                enabled = canExport,
                modifier = Modifier.fillMaxWidth()
            ) {
                Icon(Icons.Default.Share, contentDescription = null)
                Spacer(Modifier.width(8.dp))
                Text(if (state.isExporting) "Merging…" else "Merge & Share to JW Library")
            }

            OutlinedButton(
                onClick = { onSaveBackup(suggested) },
                enabled = canExport,
                modifier = Modifier.fillMaxWidth()
            ) {
                Icon(Icons.Default.Save, contentDescription = null)
                Spacer(Modifier.width(8.dp))
                Text("Save .jwlibrary File")
            }

            state.lastExportSha256?.let { sha ->
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = MaterialTheme.colorScheme.surfaceVariant,
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Column(modifier = Modifier.padding(10.dp)) {
                        Text(
                            "Export Verified (Schema v${state.preview?.targetSchemaVersion ?: 16})",
                            fontWeight = FontWeight.SemiBold,
                            color = MaterialTheme.colorScheme.tertiary
                        )
                        Text(
                            "SHA-256: ${sha.take(20)}…",
                            fontFamily = FontFamily.Monospace,
                            style = MaterialTheme.typography.labelSmall
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun OptionSwitch(label: String, checked: Boolean, onCheckedChange: (Boolean) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
    ) {
        Text(label, style = MaterialTheme.typography.bodyMedium)
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}

@Composable
private fun SettingsAndLegalDialog(
    currentTheme: BinderyThemeMode,
    onSelectTheme: (BinderyThemeMode) -> Unit,
    onDismiss: () -> Unit
) {
    val uriHandler = LocalUriHandler.current
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("Close") }
        },
        title = {
            Column {
                Text("Bindery v${BuildConfig.VERSION_NAME}", fontWeight = FontWeight.Bold)
                Text(
                    "Made by Station88 - Andrew Thomas · © 2026",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
                Text(
                    "station88retro.com",
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.clickable { uriHandler.openUri("https://station88retro.com") }
                )
            }
        },
        text = {
            Column(
                modifier = Modifier
                    .verticalScroll(rememberScrollState())
                    .fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Text("Theme", fontWeight = FontWeight.SemiBold)
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    BinderyThemeMode.entries.forEach { mode ->
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { onSelectTheme(mode) }
                        ) {
                            RadioButton(selected = currentTheme == mode, onClick = { onSelectTheme(mode) })
                            Text(mode.label)
                        }
                    }
                }

                HorizontalDivider()
                Text("Legal & Trademark Disclaimer", fontWeight = FontWeight.SemiBold)

                val legalSections = listOf(
                    "1. No Affiliation or Endorsement" to
                        "Bindery is an independent, unofficial software utility created for personal backup management. It is NOT affiliated with, endorsed by, sponsored by, authorized by, or officially connected with the Watch Tower Bible and Tract Society of Pennsylvania, Watchtower Bible and Tract Society of New York, Inc., Christian Congregation of Jehovah's Witnesses, International Bible Students Association, or any of their affiliates.",
                    "2. Trademark Ownership & Nominative Fair Use" to
                        "\"JW Library\", \"JW.ORG\", \"Watchtower\", and related names, marks, and logos are trademarks or registered trademarks of the Watch Tower Bible and Tract Society of Pennsylvania. References to \"JW Library\" and \".jwlibrary\" are used solely for descriptive interoperability purposes (nominative fair use).",
                    "3. No Copyrighted Content Included" to
                        "Bindery does not include, host, download, scrape, distribute, or reproduce any copyrighted publications, media, or proprietary code from JW.ORG or JW Library. It operates exclusively offline on personal user-data backups provided by the user.",
                    "4. Privacy & Offline Operation" to
                        "All inspection, merging, and exporting happen 100% locally on your device. Bindery transmits no data to any external server.",
                    "5. Disclaimer of Warranty" to
                        "Provided \"AS IS\" without warranty of any kind. Always keep original copies of your backup files before merging or importing."
                )

                legalSections.forEach { (heading, body) ->
                    Text(heading, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold)
                    Text(body, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    )
}
