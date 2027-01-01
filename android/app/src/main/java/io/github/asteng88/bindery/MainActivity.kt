package io.github.asteng88.bindery

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.core.content.FileProvider
import io.github.asteng88.bindery.ui.BinderyScreen
import io.github.asteng88.bindery.ui.BinderyViewModel
import io.github.asteng88.bindery.ui.theme.BinderyTheme

class MainActivity : ComponentActivity() {
    private val viewModel: BinderyViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        handleIncomingIntent(intent)

        setContent {
            val state by viewModel.uiState.collectAsState()

            val pickLauncher = rememberLauncherForActivityResult(
                contract = ActivityResultContracts.OpenMultipleDocuments()
            ) { uris ->
                if (uris.isNotEmpty()) {
                    viewModel.addUris(this, uris)
                }
            }

            val saveLauncher = rememberLauncherForActivityResult(
                contract = ActivityResultContracts.CreateDocument("application/octet-stream")
            ) { uri ->
                if (uri != null) {
                    viewModel.exportToUri(this, uri)
                }
            }

            BinderyTheme(mode = state.themeMode) {
                BinderyScreen(
                    state = state,
                    onPickBackups = { pickLauncher.launch(arrayOf("*/*")) },
                    onMoveUp = viewModel::moveUp,
                    onMoveDown = viewModel::moveDown,
                    onRemove = viewModel::removeAt,
                    onClearAll = viewModel::clearAll,
                    onUpdateOptions = viewModel::updateOptions,
                    onSaveBackup = { suggestedName -> saveLauncher.launch(suggestedName) },
                    onShareBackup = {
                        viewModel.exportForShare(this) { exportedFile ->
                            val contentUri = FileProvider.getUriForFile(
                                this,
                                "${BuildConfig.APPLICATION_ID}.fileprovider",
                                exportedFile
                            )
                            val shareIntent = Intent(Intent.ACTION_SEND).apply {
                                type = "application/octet-stream"
                                putExtra(Intent.EXTRA_STREAM, contentUri)
                                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                            }
                            startActivity(Intent.createChooser(shareIntent, "Import into JW Library"))
                        }
                    },
                    onSetTheme = viewModel::setThemeMode,
                    onDismissMessage = viewModel::clearMessages
                )
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIncomingIntent(intent)
    }

    private fun handleIncomingIntent(intent: Intent?) {
        if (intent == null) return
        val uris = mutableListOf<Uri>()
        when (intent.action) {
            Intent.ACTION_VIEW -> {
                intent.data?.let { uris += it }
            }
            Intent.ACTION_SEND -> {
                val extraUri = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableExtra(Intent.EXTRA_STREAM)
                }
                extraUri?.let { uris += it }
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                val extraUris = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
                }
                if (extraUris != null) uris += extraUris
            }
        }
        if (uris.isNotEmpty()) {
            viewModel.addUris(this, uris)
        }
    }
}
