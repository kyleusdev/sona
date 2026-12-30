package dev.kyleus.sona.ui.components

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.kyleus.sona.model.AppLanguage
import dev.kyleus.sona.model.CustomEqPreset
import dev.kyleus.sona.model.EqPreset
import dev.kyleus.sona.model.ReverbPreset
import dev.kyleus.sona.model.SoundSettings
import dev.kyleus.sona.model.SpatialMode
import dev.kyleus.sona.ui.theme.LocalSonaTokens
import kotlin.math.roundToInt

/**
 * Sona Sound Panel modal sheet matching Sona Desktop:
 * - Slowed / Default / Speed presets + fine playback speed slider (0.5x..2.0x)
 * - 10-band vertical capsule EQ + 5 built-in presets + save/apply/delete custom user presets
 * - Preamp boost (-12..+12 dB) + Reset all
 * - 8D / 16D Circular Spatial Audio & Room / Hall / Atmosphere Reverb
 * - "Запомнить для трека" per-track sound memory
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SoundPanelSheet(
    sound: SoundSettings,
    customPresets: List<CustomEqPreset>,
    hasCurrentTrack: Boolean,
    isTrackRemembered: Boolean,
    lang: AppLanguage,
    onDismiss: () -> Unit,
    onToggleEq: (Boolean) -> Unit,
    onSelectPreset: (EqPreset) -> Unit,
    onSaveCustomPreset: (String) -> Unit,
    onApplyCustomPreset: (CustomEqPreset) -> Unit,
    onDeleteCustomPreset: (String) -> Unit,
    onBandChange: (Int, Float) -> Unit,
    onPreampChange: (Float) -> Unit,
    onSpeedChange: (Float) -> Unit,
    onSelectSpatial: (SpatialMode) -> Unit,
    onSelectReverb: (ReverbPreset) -> Unit,
    onToggleRemember: () -> Unit,
    onReset: () -> Unit,
) {
    val tk = LocalSonaTokens.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var customName by remember { mutableStateOf("") }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = tk.surface,
        contentColor = tk.text,
        dragHandle = {
            Box(
                modifier = Modifier
                    .padding(vertical = 12.dp)
                    .width(40.dp)
                    .height(4.dp)
                    .clip(CircleShape)
                    .background(tk.borderHover),
            )
        },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .navigationBarsPadding()
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            // Header
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = lang.t("Панель звука", "Sound Panel"),
                    fontSize = 20.sp,
                    fontWeight = FontWeight.Bold,
                    color = tk.text,
                )
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        text = lang.t("Сбросить", "Reset"),
                        fontSize = 12.sp,
                        color = tk.muted,
                        modifier = Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .clickable(onClick = onReset)
                            .padding(horizontal = 8.dp, vertical = 4.dp),
                    )
                    Switch(
                        checked = sound.eqEnabled,
                        onCheckedChange = onToggleEq,
                        colors = SwitchDefaults.colors(
                            checkedThumbColor = tk.onAccent,
                            checkedTrackColor = tk.accent,
                            uncheckedThumbColor = tk.muted,
                            uncheckedTrackColor = tk.raised,
                        ),
                    )
                }
            }

            // Playback Speed (Slowed / Default / Speed)
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(lang.t("Скорость", "Speed"), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = tk.text)
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        listOf(
                            "Slowed" to 0.85f,
                            "Default" to 1.0f,
                            "Speed" to 1.25f,
                        ).forEach { (label, spd) ->
                            val selected = kotlin.math.abs(sound.speed - spd) < 0.02f
                            SmallChoiceChip(
                                label = label,
                                selected = selected,
                                onClick = { onSpeedChange(spd) },
                            )
                        }
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Slider(
                        value = sound.speed,
                        onValueChange = onSpeedChange,
                        valueRange = 0.5f..2.0f,
                        modifier = Modifier.weight(1f),
                        colors = SliderDefaults.colors(
                            thumbColor = tk.accent,
                            activeTrackColor = tk.accent,
                            inactiveTrackColor = tk.raised,
                        ),
                    )
                    Spacer(Modifier.width(10.dp))
                    Text(
                        text = "%.2f×".format(sound.speed),
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                        color = tk.muted,
                    )
                }
            }

            // Built-in EQ Presets with rolling pill
            val presetIdx = EqPreset.BUILTIN.indexOf(sound.preset).coerceAtLeast(0)
            RollingPillSelector(
                labels = EqPreset.BUILTIN.map { it.label(lang) },
                selectedIndex = presetIdx,
                onSelect = { idx -> onSelectPreset(EqPreset.BUILTIN[idx]) },
            )

            // 10-band Vertical Capsule Sliders
            Surface(
                shape = RoundedCornerShape(18.dp),
                color = tk.background.copy(alpha = 0.65f),
                border = BorderStroke(1.dp, tk.border),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 10.dp, vertical = 14.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    for (i in 0 until 10) {
                        val db = sound.bands.getOrElse(i) { 0f }
                        VerticalCapsuleBand(
                            freqLabel = EqPreset.FREQ_LABELS[i],
                            gainDb = db,
                            enabled = sound.eqEnabled,
                            onChange = { onBandChange(i, it) },
                            modifier = Modifier.weight(1f),
                        )
                    }
                }
            }

            // Save custom EQ preset row (just like Sona Desktop!)
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedTextField(
                    value = customName,
                    onValueChange = { customName = it.take(28) },
                    placeholder = {
                        Text(
                            lang.t("Название своего пресета EQ...", "Custom EQ preset name..."),
                            fontSize = 12.sp,
                            color = tk.subtle,
                        )
                    },
                    singleLine = true,
                    shape = RoundedCornerShape(14.dp),
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedBorderColor = tk.accent,
                        unfocusedBorderColor = tk.border,
                        focusedTextColor = tk.text,
                        unfocusedTextColor = tk.text,
                    ),
                    modifier = Modifier.weight(1f),
                )
                SmallChoiceChip(
                    label = lang.t("Сохранить", "Save"),
                    selected = customName.isNotBlank(),
                    onClick = {
                        onSaveCustomPreset(customName)
                        customName = ""
                    },
                )
            }

            if (customPresets.isNotEmpty()) {
                LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(customPresets, key = { it.id }) { preset ->
                        Surface(
                            shape = CircleShape,
                            color = tk.raised,
                            border = BorderStroke(0.75.dp, tk.border),
                        ) {
                            Row(
                                modifier = Modifier
                                    .clickable { onApplyCustomPreset(preset) }
                                    .padding(start = 12.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Text(preset.name, fontSize = 12.sp, fontWeight = FontWeight.Medium, color = tk.text)
                                Box(
                                    modifier = Modifier
                                        .size(18.dp)
                                        .clip(CircleShape)
                                        .clickable { onDeleteCustomPreset(preset.id) },
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Icon(Icons.Rounded.Close, null, tint = tk.muted, modifier = Modifier.size(13.dp))
                                }
                            }
                        }
                    }
                }
            }

            // Preamp Boost
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(lang.t("Усиление", "Preamp"), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = tk.text)
                    val rounded = sound.preampDb.roundToInt()
                    Text(
                        text = "${if (rounded > 0) "+" else ""}$rounded ${lang.t("дБ", "dB")}",
                        fontSize = 12.sp,
                        color = tk.muted,
                    )
                }
                Slider(
                    value = sound.preampDb,
                    onValueChange = onPreampChange,
                    valueRange = -12f..12f,
                    colors = SliderDefaults.colors(
                        thumbColor = tk.accent,
                        activeTrackColor = tk.accent,
                        inactiveTrackColor = tk.raised,
                    ),
                )
            }

            // Spatial Audio (8D / 16D) + Stereo Reverb + Remember for Track
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(lang.t("Пространство", "Spatial"), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = tk.text)
                    if (hasCurrentTrack) {
                        SmallChoiceChip(
                            label = if (isTrackRemembered) {
                                lang.t("Запомнено ✓", "Remembered ✓")
                            } else {
                                lang.t("Запомнить для трека", "Save for track")
                            },
                            selected = isTrackRemembered,
                            onClick = onToggleRemember,
                        )
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(lang.t("Звук по кругу", "Spatial 8D/16D"), fontSize = 13.sp, color = tk.muted)
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        SpatialMode.entries.forEach { mode ->
                            SmallChoiceChip(
                                label = mode.label(lang),
                                selected = sound.spatialMode == mode,
                                onClick = { onSelectSpatial(mode) },
                            )
                        }
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(lang.t("Эхо", "Reverb"), fontSize = 13.sp, color = tk.muted)
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        ReverbPreset.entries.forEach { rev ->
                            SmallChoiceChip(
                                label = rev.label(lang),
                                selected = sound.reverbPreset == rev,
                                onClick = { onSelectReverb(rev) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun VerticalCapsuleBand(
    freqLabel: String,
    gainDb: Float,
    enabled: Boolean,
    onChange: (Float) -> Unit,
    modifier: Modifier = Modifier,
) {
    val tk = LocalSonaTokens.current
    val frac = ((gainDb + 12f) / 24f).coerceIn(0f, 1f)
    val trackHeight = 112.dp
    val rounded = gainDb.roundToInt()

    Column(
        modifier = modifier,
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            text = if (rounded > 0) "+$rounded" else "$rounded",
            fontSize = 9.sp,
            color = if (enabled && rounded != 0) tk.text else tk.subtle,
        )
        Box(
            modifier = Modifier
                .width(16.dp)
                .height(trackHeight)
                .clip(CircleShape)
                .background(tk.raised)
                .border(0.75.dp, tk.border, CircleShape)
                .pointerInput(gainDb) {
                    detectVerticalDragGestures { change, _ ->
                        change.consume()
                        val yFrac = (1f - (change.position.y / size.height.toFloat())).coerceIn(0f, 1f)
                        val newDb = (yFrac * 24f - 12f).coerceIn(-12f, 12f)
                        onChange(newDb)
                    }
                },
            contentAlignment = Alignment.BottomCenter,
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(trackHeight * frac)
                    .clip(CircleShape)
                    .background(if (enabled) tk.accent else tk.muted.copy(alpha = 0.4f)),
            )
        }
        Text(
            text = freqLabel,
            fontSize = 9.sp,
            color = tk.subtle,
        )
    }
}

@Composable
fun SmallChoiceChip(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val tk = LocalSonaTokens.current
    Surface(
        modifier = modifier.clickable(onClick = onClick),
        shape = CircleShape,
        color = if (selected) tk.accent else tk.raised,
        border = if (selected) null else BorderStroke(0.75.dp, tk.border),
    ) {
        Text(
            text = label,
            fontSize = 12.sp,
            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
            color = if (selected) tk.onAccent else tk.text,
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
        )
    }
}
