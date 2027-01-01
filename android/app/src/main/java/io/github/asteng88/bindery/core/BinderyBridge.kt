package io.github.asteng88.bindery.core

import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json

object BinderyBridge {
    init {
        System.loadLibrary("bindery_android_ffi")
    }

    @JvmStatic
    external fun inspectBackup(path: String): String

    @JvmStatic
    external fun previewMerge(pathsJson: String, optionsJson: String): String

    @JvmStatic
    external fun exportMerge(pathsJson: String, optionsJson: String, outputPath: String): String

    val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    fun inspect(path: String): InspectResponse =
        json.decodeFromString(inspectBackup(path))

    fun preview(paths: List<String>, options: MergeOptionsDto): PreviewResponse =
        json.decodeFromString(
            previewMerge(json.encodeToString(paths), json.encodeToString(options))
        )

    fun export(paths: List<String>, options: MergeOptionsDto, outputPath: String): ExportResponse =
        json.decodeFromString(
            exportMerge(json.encodeToString(paths), json.encodeToString(options), outputPath)
        )
}

@Serializable
data class StatsDto(
    val locations: Int = 0,
    val notes: Int = 0,
    val highlights: Int = 0,
    val blockRanges: Int = 0,
    val bookmarks: Int = 0,
    val tags: Int = 0,
    val tagMaps: Int = 0,
    val inputFields: Int = 0,
    val playlists: Int = 0,
    val mediaFiles: Int = 0,
    val extraTables: Int = 0,
    val extraRows: Int = 0
)

@Serializable
data class InspectResponse(
    val ok: Boolean = false,
    val error: String? = null,
    val fileName: String = "",
    val deviceName: String = "",
    val schemaVersion: Int = 0,
    val lastModified: String = "",
    val fileSizeBytes: Long = 0,
    val stats: StatsDto = StatsDto()
)

@Serializable
data class MergeOptionsDto(
    val conflictPolicy: String = "newest",
    val includeNotes: Boolean = true,
    val includeHighlights: Boolean = true,
    val includeBookmarks: Boolean = true,
    val includeTags: Boolean = true,
    val includePlaylists: Boolean = true,
    val includeInputFields: Boolean = true,
    val outputDeviceName: String = "Bindery"
)

@Serializable
data class ConflictDto(
    val kind: String = "",
    val identifier: String = "",
    val resolution: String = "",
    val detail: String = ""
)

@Serializable
data class NotePreviewDto(
    val title: String = "",
    val content: String = "",
    val lastModified: String = ""
)

@Serializable
data class PreviewResponse(
    val ok: Boolean = false,
    val error: String? = null,
    val targetSchemaVersion: Int = 16,
    val adoptedFutureSchema: String? = null,
    val schemaUpgrades: List<String> = emptyList(),
    val warnings: List<String> = emptyList(),
    val outputStats: StatsDto = StatsDto(),
    val deduplicatedNotes: Int = 0,
    val deduplicatedHighlights: Int = 0,
    val deduplicatedLocations: Int = 0,
    val deduplicatedTags: Int = 0,
    val deduplicatedBookmarks: Int = 0,
    val conflicts: List<ConflictDto> = emptyList(),
    val notes: List<NotePreviewDto> = emptyList(),
    val defaultOutputFileName: String = "UserdataBackup_Bindery.jwlibrary"
)

@Serializable
data class ExportResponse(
    val ok: Boolean = false,
    val error: String? = null,
    val sha256: String = "",
    val targetSchemaVersion: Int = 16,
    val outputStats: StatsDto = StatsDto()
)
