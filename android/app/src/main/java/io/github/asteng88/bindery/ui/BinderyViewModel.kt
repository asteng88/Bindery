package io.github.asteng88.bindery.ui

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.asteng88.bindery.core.BinderyBridge
import io.github.asteng88.bindery.core.InspectResponse
import io.github.asteng88.bindery.core.MergeOptionsDto
import io.github.asteng88.bindery.core.PreviewResponse
import io.github.asteng88.bindery.ui.theme.BinderyThemeMode
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.UUID

data class LoadedBackup(
    val localPath: String,
    val displayName: String,
    val info: InspectResponse
)

data class BinderyUiState(
    val themeMode: BinderyThemeMode = BinderyThemeMode.SYSTEM,
    val backups: List<LoadedBackup> = emptyList(),
    val options: MergeOptionsDto = MergeOptionsDto(),
    val preview: PreviewResponse? = null,
    val isLoading: Boolean = false,
    val isExporting: Boolean = false,
    val statusMessage: String? = null,
    val errorMessage: String? = null,
    val lastExportSha256: String? = null,
    val lastExportFileName: String? = null
)

class BinderyViewModel : ViewModel() {
    private val _uiState = MutableStateFlow(BinderyUiState())
    val uiState: StateFlow<BinderyUiState> = _uiState.asStateFlow()

    fun setThemeMode(mode: BinderyThemeMode) {
        _uiState.update { it.copy(themeMode = mode) }
    }

    fun clearMessages() {
        _uiState.update { it.copy(statusMessage = null, errorMessage = null) }
    }

    fun addUris(context: Context, uris: List<Uri>) {
        if (uris.isEmpty()) return
        viewModelScope.launch {
            _uiState.update { it.copy(isLoading = true, errorMessage = null) }
            val newlyLoaded = mutableListOf<LoadedBackup>()
            var lastErr: String? = null

            withContext(Dispatchers.IO) {
                val inputDir = File(context.cacheDir, "inputs").apply { mkdirs() }
                for (uri in uris) {
                    try {
                        val displayName = resolveDisplayName(context, uri)
                        val safeName = displayName.replace(Regex("[^A-Za-z0-9._-]"), "_")
                        val dest = File(inputDir, "${UUID.randomUUID().toString().take(8)}_$safeName")
                        context.contentResolver.openInputStream(uri)?.use { inp ->
                            dest.outputStream().use { out -> inp.copyTo(out) }
                        } ?: throw IllegalStateException("Unable to open selected file.")

                        val info = BinderyBridge.inspect(dest.absolutePath)
                        if (info.ok) {
                            newlyLoaded += LoadedBackup(
                                localPath = dest.absolutePath,
                                displayName = displayName,
                                info = info
                            )
                        } else {
                            dest.delete()
                            lastErr = info.error ?: "Invalid .jwlibrary archive."
                        }
                    } catch (e: Exception) {
                        lastErr = e.message ?: "Failed to read backup."
                    }
                }
            }

            _uiState.update { st ->
                st.copy(
                    backups = st.backups + newlyLoaded,
                    isLoading = false,
                    errorMessage = lastErr,
                    statusMessage = if (newlyLoaded.isNotEmpty()) {
                        "Loaded ${newlyLoaded.size} backup(s)"
                    } else st.statusMessage
                )
            }
            recomputePreview()
        }
    }

    fun removeAt(index: Int) {
        val list = _uiState.value.backups.toMutableList()
        if (index !in list.indices) return
        val removed = list.removeAt(index)
        File(removed.localPath).delete()
        _uiState.update { it.copy(backups = list, lastExportSha256 = null) }
        recomputePreview()
    }

    fun moveUp(index: Int) {
        val list = _uiState.value.backups.toMutableList()
        if (index <= 0 || index >= list.size) return
        val item = list.removeAt(index)
        list.add(index - 1, item)
        _uiState.update { it.copy(backups = list) }
        recomputePreview()
    }

    fun moveDown(index: Int) {
        val list = _uiState.value.backups.toMutableList()
        if (index < 0 || index >= list.size - 1) return
        val item = list.removeAt(index)
        list.add(index + 1, item)
        _uiState.update { it.copy(backups = list) }
        recomputePreview()
    }

    fun clearAll() {
        _uiState.value.backups.forEach { File(it.localPath).delete() }
        _uiState.update {
            it.copy(
                backups = emptyList(),
                preview = null,
                lastExportSha256 = null,
                lastExportFileName = null
            )
        }
    }

    fun updateOptions(transform: (MergeOptionsDto) -> MergeOptionsDto) {
        _uiState.update { it.copy(options = transform(it.options)) }
        recomputePreview()
    }

    private fun recomputePreview() {
        val state = _uiState.value
        if (state.backups.isEmpty()) {
            _uiState.update { it.copy(preview = null) }
            return
        }
        val paths = state.backups.map { it.localPath }
        val opts = state.options
        viewModelScope.launch {
            val res = withContext(Dispatchers.IO) {
                BinderyBridge.preview(paths, opts)
            }
            if (res.ok) {
                _uiState.update { it.copy(preview = res, errorMessage = null) }
            } else {
                _uiState.update { it.copy(errorMessage = res.error ?: "Preview failed.") }
            }
        }
    }

    fun exportToUri(context: Context, destinationUri: Uri) {
        val state = _uiState.value
        if (state.backups.isEmpty() || state.isExporting) return
        val paths = state.backups.map { it.localPath }
        val opts = state.options
        val suggestedName = state.preview?.defaultOutputFileName ?: "UserdataBackup_Bindery.jwlibrary"

        viewModelScope.launch {
            _uiState.update { it.copy(isExporting = true, errorMessage = null) }
            val result = withContext(Dispatchers.IO) {
                val exportDir = File(context.cacheDir, "exports").apply { mkdirs() }
                val tmpOut = File(exportDir, suggestedName)
                val res = BinderyBridge.export(paths, opts, tmpOut.absolutePath)
                if (res.ok) {
                    context.contentResolver.openOutputStream(destinationUri)?.use { out ->
                        tmpOut.inputStream().use { inp -> inp.copyTo(out) }
                    } ?: return@withContext res.copy(ok = false, error = "Could not write to selected location.")
                }
                res
            }
            _uiState.update {
                if (result.ok) {
                    it.copy(
                        isExporting = false,
                        lastExportSha256 = result.sha256,
                        lastExportFileName = suggestedName,
                        statusMessage = "Saved unified Schema v${result.targetSchemaVersion} backup!"
                    )
                } else {
                    it.copy(
                        isExporting = false,
                        errorMessage = result.error ?: "Export failed."
                    )
                }
            }
        }
    }

    fun exportForShare(context: Context, onReady: (File) -> Unit) {
        val state = _uiState.value
        if (state.backups.isEmpty() || state.isExporting) return
        val paths = state.backups.map { it.localPath }
        val opts = state.options
        val suggestedName = state.preview?.defaultOutputFileName ?: "UserdataBackup_Bindery.jwlibrary"

        viewModelScope.launch {
            _uiState.update { it.copy(isExporting = true, errorMessage = null) }
            val exportDir = File(context.cacheDir, "exports").apply { mkdirs() }
            val outFile = File(exportDir, suggestedName)
            val result = withContext(Dispatchers.IO) {
                BinderyBridge.export(paths, opts, outFile.absolutePath)
            }
            if (result.ok) {
                _uiState.update {
                    it.copy(
                        isExporting = false,
                        lastExportSha256 = result.sha256,
                        lastExportFileName = suggestedName,
                        statusMessage = "Ready to share Schema v${result.targetSchemaVersion} backup!"
                    )
                }
                onReady(outFile)
            } else {
                _uiState.update {
                    it.copy(
                        isExporting = false,
                        errorMessage = result.error ?: "Export failed."
                    )
                }
            }
        }
    }

    private fun resolveDisplayName(context: Context, uri: Uri): String {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (idx >= 0) {
                        val name = cursor.getString(idx)
                        if (!name.isNullOrBlank()) return name
                    }
                }
            }
        return uri.lastPathSegment?.substringAfterLast('/') ?: "backup.jwlibrary"
    }
}
