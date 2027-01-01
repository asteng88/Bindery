package io.github.asteng88.bindery.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

enum class BinderyThemeMode(val label: String) {
    SYSTEM("System"),
    FLUENT_DARK("Fluent Dark"),
    FLUENT_LIGHT("Fluent Light"),
    MIDNIGHT_PLUM("Midnight Plum"),
    OBSIDIAN_PAPER("Obsidian Paper")
}

private val FluentDarkColors = darkColorScheme(
    primary = Color(0xFF60CDFF),
    onPrimary = Color(0xFF002438),
    secondary = Color(0xFF4CC2FF),
    tertiary = Color(0xFF6CCB5F),
    background = Color(0xFF1C1C1C),
    surface = Color(0xFF252525),
    surfaceVariant = Color(0xFF2E2E2E),
    onBackground = Color(0xFFF3F3F3),
    onSurface = Color(0xFFF3F3F3),
    onSurfaceVariant = Color(0xFFB5B5B5),
    outline = Color(0xFF3D3D3D)
)

private val FluentLightColors = lightColorScheme(
    primary = Color(0xFF0067C0),
    onPrimary = Color.White,
    secondary = Color(0xFF0078D4),
    tertiary = Color(0xFF0F7B0F),
    background = Color(0xFFF3F3F3),
    surface = Color(0xFFFFFFFF),
    surfaceVariant = Color(0xFFEAEAEA),
    onBackground = Color(0xFF1B1B1B),
    onSurface = Color(0xFF1B1B1B),
    onSurfaceVariant = Color(0xFF5D5D5D),
    outline = Color(0xFFD6D6D6)
)

private val MidnightPlumColors = darkColorScheme(
    primary = Color(0xFFBD93F9),
    onPrimary = Color(0xFF1E1A2E),
    secondary = Color(0xFF8BE9FD),
    tertiary = Color(0xFF50FA7B),
    background = Color(0xFF282A36),
    surface = Color(0xFF313444),
    surfaceVariant = Color(0xFF3B3F52),
    onBackground = Color(0xFFF8F8F2),
    onSurface = Color(0xFFF8F8F2),
    onSurfaceVariant = Color(0xFFB4BBD0),
    outline = Color(0xFF4D526B)
)

private val ObsidianPaperColors = darkColorScheme(
    primary = Color(0xFF7DA6FF),
    onPrimary = Color(0xFF0E182B),
    secondary = Color(0xFF63D2FF),
    tertiary = Color(0xFF5CD690),
    background = Color(0xFF16181D),
    surface = Color(0xFF1E2128),
    surfaceVariant = Color(0xFF272B34),
    onBackground = Color(0xFFECEFF4),
    onSurface = Color(0xFFECEFF4),
    onSurfaceVariant = Color(0xFFA0A8B8),
    outline = Color(0xFF343A46)
)

@Composable
fun BinderyTheme(
    mode: BinderyThemeMode = BinderyThemeMode.SYSTEM,
    content: @Composable () -> Unit
) {
    val dark = isSystemInDarkTheme()
    val colors = when (mode) {
        BinderyThemeMode.SYSTEM -> if (dark) FluentDarkColors else FluentLightColors
        BinderyThemeMode.FLUENT_DARK -> FluentDarkColors
        BinderyThemeMode.FLUENT_LIGHT -> FluentLightColors
        BinderyThemeMode.MIDNIGHT_PLUM -> MidnightPlumColors
        BinderyThemeMode.OBSIDIAN_PAPER -> ObsidianPaperColors
    }
    MaterialTheme(
        colorScheme = colors,
        content = content
    )
}
