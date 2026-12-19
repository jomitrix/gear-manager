"""PyQt6 Graphical User Interface for Gear Manager (100% Pure IPC Client).

Clean, native desktop interface adapting seamlessly to the user's Linux theme
(KDE Breeze, GNOME, etc.). All hardware I/O, per-key lighting, battery polling,
system tray, and low-battery notifications run in the ultra-lightweight Rust
`gear-daemon` process; this GUI communicates exclusively over the Unix IPC socket.
"""

import logging
import os
import shutil
import subprocess
import sys
from typing import Any, Dict, Optional

from PyQt6.QtCore import Qt, QTimer
from PyQt6.QtGui import QColor, QIcon, QPainter, QPen, QPixmap
from PyQt6.QtWidgets import (
    QApplication,
    QCheckBox,
    QColorDialog,
    QComboBox,
    QFormLayout,
    QFrame,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QInputDialog,
    QLabel,
    QLineEdit,
    QMainWindow,
    QMessageBox,
    QProgressBar,
    QPushButton,
    QScrollArea,
    QSlider,
    QSpinBox,
    QStyle,
    QTabWidget,
    QVBoxLayout,
    QWidget,
)

from .config import (
    ensure_daemon_running,
    has_systemd_user_unit,
    is_autostart_enabled,
    is_daemon_running,
    load_config,
    send_daemon_ipc,
    set_autostart_enabled,
)
from .constants import (
    BASE_COLOR_PRESETS,
    FADE_PRESETS,
    KEYBOARD_EFFECTS,
    PER_KEY_EFFECTS,
    REACTIVE_COLOR_PRESETS,
    WAVE_DIRECTIONS,
)

logger = logging.getLogger("gear.gui")

EFFECT_KEY_TO_INDEX = {key: idx for idx, (key, _) in enumerate(KEYBOARD_EFFECTS)}
EFFECT_ALIASES = {
    "static": "static",
    "statico": "static",
    "color": "static",
    "solid": "static",
    "reactive": "reactive",
    "reattivo": "reactive",
    "echopress": "reactive",
    "echo": "reactive",
    "reactive_rainbow": "reactive_rainbow",
    "rainbow_reactive": "reactive_rainbow",
    "arcobaleno_reattivo": "reactive_rainbow",
    "random": "reactive_rainbow",
    "ripple": "ripple",
    "onda_tocco": "ripple",
    "heatmap": "heatmap",
    "mappa_termica": "heatmap",
    "breathe": "breathe",
    "respiro": "breathe",
    "pulse": "breathe",
    "cycle": "cycle",
    "ciclo": "cycle",
    "rainbow": "cycle",
    "spettro": "cycle",
    "ciclo colori": "cycle",
    "wave": "wave",
    "onda": "wave",
    "colorwave": "wave",
    "off": "off",
    "spento": "off",
    "disabled": "off",
}


def make_color_icon(hex_code: str, size: int = 20) -> QIcon:
    """Create a crisp color swatch icon with a subtle border so black/white are clearly visible."""
    col = QColor(hex_code)
    if not col.isValid():
        col = QColor("#00B8FC")
    pix = QPixmap(size, size)
    pix.fill(col)
    painter = QPainter(pix)
    painter.setPen(QPen(QColor(128, 128, 128, 180), 1))
    painter.drawRect(0, 0, size - 1, size - 1)
    painter.end()
    return QIcon(pix)


def normalize_hex(text: str, fallback: str = "#00B8FC") -> str:
    s = (text or "").strip()
    if not s.startswith("#"):
        s = "#" + s
    col = QColor(s)
    if col.isValid():
        return col.name().upper()
    return fallback


class GearMainWindow(QMainWindow):
    """Main window adapting to the user's native desktop environment theme."""

    def __init__(self):
        super().__init__()
        self.setWindowTitle("Gear Manager")
        self.resize(700, 740)
        self.setMinimumSize(660, 680)

        # Ensure background Rust daemon is running before loading authoritative config
        self._daemon_connected = ensure_daemon_running(wait_sec=2.5)
        self.config: Dict[str, Any] = load_config()
        self._last_synced_profile: Optional[str] = self.config.get("active_profile")
        self._last_active_bri: int = self.config.get("g515", {}).get("brightness", 100) or 100

        # App Icon
        icon_path = os.path.join(os.path.dirname(__file__), "assets", "icon.svg")
        if os.path.exists(icon_path):
            self.app_icon = QIcon(icon_path)
            self.setWindowIcon(self.app_icon)
        else:
            self.app_icon = self.style().standardIcon(QStyle.StandardPixmap.SP_ComputerIcon)

        # Build UI with native system widgets
        self._build_ui()

        # Fetch live config & status from daemon
        initial_summary = None
        if self._daemon_connected:
            resp = send_daemon_ipc({"cmd": "get_config"}, timeout=3.0)
            if resp and resp.get("success"):
                if resp.get("config"):
                    self.config = resp["config"]
                    self._last_synced_profile = self.config.get("active_profile")
                initial_summary = resp.get("summary")

        self._load_ui_from_config()
        self._update_daemon_badge()
        if initial_summary:
            self._update_overview_from_daemon(initial_summary)

        # Periodic status sync from daemon (daemon polls hardware cleanly in background)
        self.poll_timer = QTimer(self)
        self.poll_timer.timeout.connect(lambda: self._refresh_all_devices(force_hw=False))
        poll_interval = int(self.config.get("general", {}).get("poll_interval_sec", 5))
        self.poll_timer.start(max(2, poll_interval) * 1000)

        if not initial_summary:
            self._refresh_all_devices(force_hw=False)

    # --- IPC Helper ---

    def _ipc_call(self, payload: Dict[str, Any], timeout: float = 4.0) -> Optional[Dict[str, Any]]:
        """Send an IPC request to gear-daemon, attempting a reconnect if needed."""
        if not is_daemon_running():
            ensure_daemon_running(wait_sec=2.0)
        resp = send_daemon_ipc(payload, timeout=timeout)
        self._daemon_connected = resp is not None
        self._update_daemon_badge()
        return resp

    def _update_daemon_badge(self):
        if not hasattr(self, "lbl_daemon_status"):
            return
        if self._daemon_connected:
            mode = "systemd --user" if has_systemd_user_unit() else "background"
            self.lbl_daemon_status.setText(f"🟢 Connesso a gear-daemon ({mode})")
        else:
            self.lbl_daemon_status.setText("🔴 gear-daemon non raggiungibile")

    # --- UI Layout ---

    def _build_ui(self):
        central = QWidget(self)
        self.setCentralWidget(central)
        root_layout = QVBoxLayout(central)
        root_layout.setContentsMargins(12, 12, 12, 12)
        root_layout.setSpacing(10)

        # 1. Device Overview Box with Management Checkboxes & Battery Gauges
        root_layout.addWidget(self._create_overview_section())

        # 2. Quick Profiles Bar
        root_layout.addWidget(self._create_profiles_section())

        # 3. Native Tab Widget for Device Controls
        self.tabs = QTabWidget()
        self.tabs.addTab(self._create_keyboard_tab(), "⌨️ Tastiera (G515)")
        self.tabs.addTab(self._create_mouse_tab(), "🖱️ Mouse (DeathAdder V3)")
        self.tabs.addTab(self._create_headset_tab(), "🎧 Cuffie (BlackShark V2)")
        self.tabs.addTab(self._create_settings_tab(), "⚙️ Impostazioni")
        root_layout.addWidget(self.tabs, stretch=1)

        # Status Bar
        self.status_bar = self.statusBar()
        self.status_bar.showMessage("Pronto.")

    def _create_overview_section(self) -> QGroupBox:
        group = QGroupBox("Periferiche Gestite (Stato Batteria)")
        layout = QVBoxLayout(group)
        layout.setContentsMargins(10, 10, 10, 10)
        layout.setSpacing(8)

        grid = QGridLayout()
        grid.setSpacing(8)

        grid.addWidget(QLabel("<b>Periferica</b>"), 0, 0)
        grid.addWidget(QLabel("<b>Livello Batteria</b>"), 0, 1)
        grid.addWidget(QLabel("<b>Stato</b>"), 0, 2)

        # 1. Logitech G515 Keyboard Row
        self.chk_kb = QCheckBox("⌨️ Logitech G515 TKL")
        self.chk_kb.setToolTip("Abilita o disabilita il monitoraggio della tastiera nel tray")
        self.chk_kb.toggled.connect(lambda v: self._on_device_managed_toggled("logitech_g515", v))
        self.pbar_kb = QProgressBar()
        self.pbar_kb.setRange(0, 100)
        self.pbar_kb.setTextVisible(True)
        self.pbar_kb.setFormat("--")
        self.lbl_kb_status = QLabel("Ricerca...")
        grid.addWidget(self.chk_kb, 1, 0)
        grid.addWidget(self.pbar_kb, 1, 1)
        grid.addWidget(self.lbl_kb_status, 1, 2)

        # 2. Razer DeathAdder Mouse Row
        self.chk_mouse = QCheckBox("🖱️ Razer DeathAdder V3")
        self.chk_mouse.setToolTip("Abilita o disabilita il monitoraggio del mouse nel tray")
        self.chk_mouse.toggled.connect(lambda v: self._on_device_managed_toggled("razer_deathadder", v))
        self.pbar_mouse = QProgressBar()
        self.pbar_mouse.setRange(0, 100)
        self.pbar_mouse.setTextVisible(True)
        self.pbar_mouse.setFormat("--")
        self.lbl_mouse_status = QLabel("Ricerca...")
        grid.addWidget(self.chk_mouse, 2, 0)
        grid.addWidget(self.pbar_mouse, 2, 1)
        grid.addWidget(self.lbl_mouse_status, 2, 2)

        # 3. Razer BlackShark Headset Row
        self.chk_hs = QCheckBox("🎧 Razer BlackShark V2")
        self.chk_hs.setToolTip("Abilita o disabilita il monitoraggio delle cuffie nel tray")
        self.chk_hs.toggled.connect(lambda v: self._on_device_managed_toggled("razer_blackshark", v))
        self.pbar_hs = QProgressBar()
        self.pbar_hs.setRange(0, 100)
        self.pbar_hs.setTextVisible(True)
        self.pbar_hs.setFormat("--")
        self.lbl_hs_status = QLabel("Ricerca...")
        grid.addWidget(self.chk_hs, 3, 0)
        grid.addWidget(self.pbar_hs, 3, 1)
        grid.addWidget(self.lbl_hs_status, 3, 2)

        layout.addLayout(grid)

        btn_refresh = QPushButton("Aggiorna Stato Periferiche")
        btn_refresh.setMinimumHeight(28)
        btn_refresh.clicked.connect(lambda: self._refresh_all_devices(force_hw=True))
        layout.addWidget(btn_refresh)

        return group

    def _create_profiles_section(self) -> QGroupBox:
        group = QGroupBox("Profili Rapidi (Tastiera + Mouse)")
        row = QHBoxLayout(group)
        row.setContentsMargins(10, 8, 10, 8)
        row.setSpacing(8)

        self.combo_profiles = QComboBox()
        self.combo_profiles.setMinimumHeight(28)
        self.combo_profiles.setToolTip("Seleziona un profilo salvato da applicare o eliminare")
        row.addWidget(self.combo_profiles, stretch=1)

        self.btn_prof_apply = QPushButton("Applica Profilo")
        self.btn_prof_apply.setMinimumHeight(28)
        self.btn_prof_apply.clicked.connect(self._on_apply_profile)
        row.addWidget(self.btn_prof_apply)

        self.btn_prof_save = QPushButton("Salva Corrente...")
        self.btn_prof_save.setMinimumHeight(28)
        self.btn_prof_save.clicked.connect(self._on_save_profile)
        row.addWidget(self.btn_prof_save)

        self.btn_prof_delete = QPushButton("Elimina")
        self.btn_prof_delete.setMinimumHeight(28)
        self.btn_prof_delete.clicked.connect(self._on_delete_profile)
        row.addWidget(self.btn_prof_delete)

        return group

    # --- 1. Keyboard Tab ---

    def _create_keyboard_tab(self) -> QWidget:
        tab = QWidget()
        outer_layout = QVBoxLayout(tab)
        outer_layout.setContentsMargins(10, 10, 10, 10)
        outer_layout.setSpacing(10)

        # Scroll area prevents controls/buttons from ever clipping on small screens or high DPI
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QFrame.Shape.NoFrame)
        scroll_content = QWidget()
        form_container = QVBoxLayout(scroll_content)
        form_container.setContentsMargins(2, 2, 6, 2)
        form_container.setSpacing(10)

        self.kb_form = QFormLayout()
        self.kb_form.setSpacing(9)

        # Effetto
        self.combo_kb_effect = QComboBox()
        self.combo_kb_effect.setMinimumHeight(28)
        for _, label in KEYBOARD_EFFECTS:
            self.combo_kb_effect.addItem(label)
        self.combo_kb_effect.currentIndexChanged.connect(self._on_kb_effect_changed)
        self.kb_form.addRow("Effetto:", self.combo_kb_effect)

        # Colore Base
        self.widget_color = QWidget()
        row_color = QHBoxLayout(self.widget_color)
        row_color.setContentsMargins(0, 0, 0, 0)
        self.btn_color_sample = QPushButton()
        self.btn_color_sample.setFixedSize(28, 28)
        self.btn_color_sample.clicked.connect(self._pick_kb_color)

        self.input_kb_hex = QLineEdit("#00B8FC")
        self.input_kb_hex.setMaxLength(7)
        self.input_kb_hex.setFixedWidth(84)
        self.input_kb_hex.setMinimumHeight(28)
        self.input_kb_hex.textEdited.connect(self._on_kb_hex_edited)

        btn_pick = QPushButton("Scegli Colore...")
        btn_pick.setMinimumHeight(28)
        btn_pick.clicked.connect(self._pick_kb_color)

        row_color.addWidget(self.btn_color_sample)
        row_color.addWidget(self.input_kb_hex)
        row_color.addWidget(btn_pick)
        row_color.addStretch()
        self.kb_form.addRow("Colore Base:", self.widget_color)

        # Preset Base
        self.widget_presets = QWidget()
        row_presets = QHBoxLayout(self.widget_presets)
        row_presets.setContentsMargins(0, 0, 0, 0)
        for hex_val, desc in BASE_COLOR_PRESETS:
            btn_p = QPushButton()
            btn_p.setFixedSize(24, 24)
            btn_p.setIcon(make_color_icon(hex_val, 18))
            btn_p.setToolTip(f"{hex_val} — {desc}")
            btn_p.clicked.connect(lambda checked, h=hex_val: self._set_kb_color(h))
            row_presets.addWidget(btn_p)
        row_presets.addStretch()
        self.kb_form.addRow("Preset Base:", self.widget_presets)

        # Colore al Tocco / Onda
        self.widget_reactive_color = QWidget()
        row_react_color = QHBoxLayout(self.widget_reactive_color)
        row_react_color.setContentsMargins(0, 0, 0, 0)
        self.btn_reactive_sample = QPushButton()
        self.btn_reactive_sample.setFixedSize(28, 28)
        self.btn_reactive_sample.clicked.connect(self._pick_kb_reactive_color)

        self.input_kb_reactive_hex = QLineEdit("#FF8800")
        self.input_kb_reactive_hex.setMaxLength(7)
        self.input_kb_reactive_hex.setFixedWidth(84)
        self.input_kb_reactive_hex.setMinimumHeight(28)
        self.input_kb_reactive_hex.textEdited.connect(self._on_kb_reactive_hex_edited)

        btn_pick_react = QPushButton("Scegli Colore Tocco...")
        btn_pick_react.setMinimumHeight(28)
        btn_pick_react.clicked.connect(self._pick_kb_reactive_color)

        row_react_color.addWidget(self.btn_reactive_sample)
        row_react_color.addWidget(self.input_kb_reactive_hex)
        row_react_color.addWidget(btn_pick_react)
        row_react_color.addStretch()
        self.lbl_reactive_color = QLabel("Colore al Tocco:")
        self.kb_form.addRow(self.lbl_reactive_color, self.widget_reactive_color)

        # Preset Tocco
        self.widget_reactive_presets = QWidget()
        row_react_presets = QHBoxLayout(self.widget_reactive_presets)
        row_react_presets.setContentsMargins(0, 0, 0, 0)
        for hex_val, desc in REACTIVE_COLOR_PRESETS:
            btn_p = QPushButton()
            btn_p.setFixedSize(24, 24)
            btn_p.setIcon(make_color_icon(hex_val, 18))
            btn_p.setToolTip(f"{hex_val} — {desc}")
            btn_p.clicked.connect(lambda checked, h=hex_val: self._set_kb_reactive_color(h))
            row_react_presets.addWidget(btn_p)
        row_react_presets.addStretch()
        self.kb_form.addRow("Preset Tocco:", self.widget_reactive_presets)

        # Luminosità Base
        self.widget_bri = QWidget()
        row_bri = QHBoxLayout(self.widget_bri)
        row_bri.setContentsMargins(0, 0, 0, 0)
        self.slider_kb_bri = QSlider(Qt.Orientation.Horizontal)
        self.slider_kb_bri.setRange(0, 100)
        self.slider_kb_bri.setValue(100)
        self.slider_kb_bri.valueChanged.connect(self._on_kb_bri_changed)

        self.lbl_kb_bri_val = QLabel("100%")
        self.lbl_kb_bri_val.setFixedWidth(42)
        row_bri.addWidget(self.slider_kb_bri, stretch=1)
        row_bri.addWidget(self.lbl_kb_bri_val)
        self.lbl_kb_bri = QLabel("Luminosità Base:")
        self.kb_form.addRow(self.lbl_kb_bri, self.widget_bri)

        # Luminosità Tocco / Effetto (indipendente dalla base!)
        self.widget_reactive_bri = QWidget()
        row_rbri = QHBoxLayout(self.widget_reactive_bri)
        row_rbri.setContentsMargins(0, 0, 0, 0)
        self.slider_kb_react_bri = QSlider(Qt.Orientation.Horizontal)
        self.slider_kb_react_bri.setRange(1, 100)
        self.slider_kb_react_bri.setValue(100)
        self.slider_kb_react_bri.setToolTip(
            "Luminosità del colore reattivo/onda/heatmap (indipendente dalla base: puoi tenere la base al 0% o 20% e il tocco al 100%)"
        )
        self.slider_kb_react_bri.valueChanged.connect(
            lambda v: self.lbl_kb_react_bri_val.setText(f"{v}%")
        )

        self.lbl_kb_react_bri_val = QLabel("100%")
        self.lbl_kb_react_bri_val.setFixedWidth(42)
        row_rbri.addWidget(self.slider_kb_react_bri, stretch=1)
        row_rbri.addWidget(self.lbl_kb_react_bri_val)
        self.kb_form.addRow("Luminosità Effetto:", self.widget_reactive_bri)

        # Preset Dissolvenza (Scattante / Bilanciata / Morbida)
        self.widget_fade_presets = QWidget()
        row_fp = QHBoxLayout(self.widget_fade_presets)
        row_fp.setContentsMargins(0, 0, 0, 0)
        row_fp.setSpacing(6)
        for label, fi, hold, fo, tip in FADE_PRESETS:
            btn_fp = QPushButton(label)
            btn_fp.setMinimumHeight(28)
            btn_fp.setToolTip(tip)
            btn_fp.clicked.connect(
                lambda checked, a=fi, b=hold, c=fo: self._apply_fade_preset(a, b, c)
            )
            row_fp.addWidget(btn_fp)
        row_fp.addStretch()
        self.kb_form.addRow("Preset Dissolvenza:", self.widget_fade_presets)

        # Dissolvenza Entrata (ms)
        self.widget_fade_in = QWidget()
        row_fi = QHBoxLayout(self.widget_fade_in)
        row_fi.setContentsMargins(0, 0, 0, 0)
        self.slider_kb_fade_in = QSlider(Qt.Orientation.Horizontal)
        self.slider_kb_fade_in.setRange(0, 1500)
        self.slider_kb_fade_in.setSingleStep(25)
        self.slider_kb_fade_in.setValue(200)
        self.spin_kb_fade_in = QSpinBox()
        self.spin_kb_fade_in.setRange(0, 1500)
        self.spin_kb_fade_in.setSingleStep(25)
        self.spin_kb_fade_in.setSuffix(" ms")
        self.spin_kb_fade_in.setFixedWidth(96)
        self.spin_kb_fade_in.setMinimumHeight(28)
        self.spin_kb_fade_in.setValue(200)
        self.slider_kb_fade_in.valueChanged.connect(self.spin_kb_fade_in.setValue)
        self.spin_kb_fade_in.valueChanged.connect(self.slider_kb_fade_in.setValue)
        row_fi.addWidget(self.slider_kb_fade_in, stretch=1)
        row_fi.addWidget(self.spin_kb_fade_in)
        self.kb_form.addRow("Dissolvenza Entrata:", self.widget_fade_in)

        # Permanenza Effetto (ms)
        self.widget_reactive_duration = QWidget()
        row_dur = QHBoxLayout(self.widget_reactive_duration)
        row_dur.setContentsMargins(0, 0, 0, 0)
        self.slider_kb_duration = QSlider(Qt.Orientation.Horizontal)
        self.slider_kb_duration.setRange(0, 5000)
        self.slider_kb_duration.setSingleStep(50)
        self.slider_kb_duration.setValue(400)
        self.spin_kb_duration = QSpinBox()
        self.spin_kb_duration.setRange(0, 5000)
        self.spin_kb_duration.setSingleStep(50)
        self.spin_kb_duration.setSuffix(" ms")
        self.spin_kb_duration.setFixedWidth(96)
        self.spin_kb_duration.setMinimumHeight(28)
        self.spin_kb_duration.setValue(400)
        self.slider_kb_duration.valueChanged.connect(self.spin_kb_duration.setValue)
        self.spin_kb_duration.valueChanged.connect(self.slider_kb_duration.setValue)
        row_dur.addWidget(self.slider_kb_duration, stretch=1)
        row_dur.addWidget(self.spin_kb_duration)
        self.kb_form.addRow("Permanenza Colore:", self.widget_reactive_duration)

        # Dissolvenza Uscita (ms)
        self.widget_fade_out = QWidget()
        row_fo = QHBoxLayout(self.widget_fade_out)
        row_fo.setContentsMargins(0, 0, 0, 0)
        self.slider_kb_fade_out = QSlider(Qt.Orientation.Horizontal)
        self.slider_kb_fade_out.setRange(0, 3000)
        self.slider_kb_fade_out.setSingleStep(25)
        self.slider_kb_fade_out.setValue(550)
        self.spin_kb_fade_out = QSpinBox()
        self.spin_kb_fade_out.setRange(0, 3000)
        self.spin_kb_fade_out.setSingleStep(25)
        self.spin_kb_fade_out.setSuffix(" ms")
        self.spin_kb_fade_out.setFixedWidth(96)
        self.spin_kb_fade_out.setMinimumHeight(28)
        self.spin_kb_fade_out.setValue(550)
        self.slider_kb_fade_out.valueChanged.connect(self.spin_kb_fade_out.setValue)
        self.spin_kb_fade_out.valueChanged.connect(self.slider_kb_fade_out.setValue)
        row_fo.addWidget(self.slider_kb_fade_out, stretch=1)
        row_fo.addWidget(self.spin_kb_fade_out)
        self.kb_form.addRow("Dissolvenza Uscita:", self.widget_fade_out)

        # Velocità (Ripple, Heatmap, Respiro, Ciclo, Onda)
        self.spin_kb_speed = QSpinBox()
        self.spin_kb_speed.setRange(1, 10)
        self.spin_kb_speed.setValue(5)
        self.spin_kb_speed.setMinimumHeight(28)
        self.lbl_kb_speed = QLabel("Velocità Effetto (1-10):")
        self.kb_form.addRow(self.lbl_kb_speed, self.spin_kb_speed)

        # Direzione Onda (solo per Onda)
        self.combo_kb_dir = QComboBox()
        self.combo_kb_dir.setMinimumHeight(28)
        self.combo_kb_dir.addItems(WAVE_DIRECTIONS)
        self.kb_form.addRow("Direzione Onda:", self.combo_kb_dir)

        form_container.addLayout(self.kb_form)
        form_container.addStretch()
        scroll.setWidget(scroll_content)
        outer_layout.addWidget(scroll, stretch=1)

        # Action Buttons (always visible, never squished)
        row_btns = QHBoxLayout()
        self.btn_apply_kb = QPushButton("Applica alla Tastiera")
        self.btn_apply_kb.setDefault(True)
        self.btn_apply_kb.setMinimumHeight(32)
        self.btn_apply_kb.clicked.connect(self._apply_kb_lighting)
        row_btns.addWidget(self.btn_apply_kb)

        btn_off_kb = QPushButton("Spegni LED")
        btn_off_kb.setMinimumHeight(32)
        btn_off_kb.clicked.connect(self._turn_off_kb_lighting)
        row_btns.addWidget(btn_off_kb)

        btn_save_kb = QPushButton("Salva come Predefinito")
        btn_save_kb.setMinimumHeight(32)
        btn_save_kb.clicked.connect(self._save_kb_defaults)
        row_btns.addWidget(btn_save_kb)

        outer_layout.addLayout(row_btns)
        return tab

    # --- 2. Mouse Tab ---

    def _create_mouse_tab(self) -> QWidget:
        tab = QWidget()
        layout = QVBoxLayout(tab)
        layout.setContentsMargins(12, 12, 12, 12)
        layout.setSpacing(12)

        form = QFormLayout()
        form.setSpacing(10)

        # DPI
        row_dpi = QHBoxLayout()
        self.slider_dpi = QSlider(Qt.Orientation.Horizontal)
        self.slider_dpi.setRange(100, 16000)
        self.slider_dpi.setSingleStep(50)
        self.slider_dpi.setValue(1000)
        self.slider_dpi.valueChanged.connect(self._on_mouse_slider_dpi_changed)

        self.spin_dpi = QSpinBox()
        self.spin_dpi.setRange(100, 26000)
        self.spin_dpi.setSingleStep(50)
        self.spin_dpi.setValue(1000)
        self.spin_dpi.setSuffix(" DPI")
        self.spin_dpi.setFixedWidth(104)
        self.spin_dpi.setMinimumHeight(28)
        self.spin_dpi.valueChanged.connect(self._on_mouse_spin_dpi_changed)

        row_dpi.addWidget(self.slider_dpi, stretch=1)
        row_dpi.addWidget(self.spin_dpi)
        form.addRow("Risoluzione DPI:", row_dpi)

        # Preset DPI Buttons (exact user selection: 600, 800, 1000, 1200, 1600)
        row_presets = QHBoxLayout()
        for d in (600, 800, 1000, 1200, 1600):
            btn_d = QPushButton(f"{d} DPI")
            btn_d.setMinimumHeight(28)
            btn_d.clicked.connect(lambda checked, val=d: self._set_mouse_dpi(val))
            row_presets.addWidget(btn_d)
        row_presets.addStretch()
        form.addRow("Preset DPI:", row_presets)

        # Polling Rate
        self.combo_poll = QComboBox()
        self.combo_poll.setMinimumHeight(28)
        self.combo_poll.addItems(["125 Hz", "500 Hz", "1000 Hz"])
        self.combo_poll.setCurrentText("1000 Hz")
        form.addRow("Frequenza Polling:", self.combo_poll)

        # OpenRazer backend status
        self.lbl_mouse_backend = QLabel("OpenRazer (via gear-daemon)")
        form.addRow("Stato Driver:", self.lbl_mouse_backend)

        layout.addLayout(form)
        layout.addStretch()

        row_btns = QHBoxLayout()
        btn_apply_mouse = QPushButton("Applica Impostazioni Mouse")
        btn_apply_mouse.setDefault(True)
        btn_apply_mouse.setMinimumHeight(32)
        btn_apply_mouse.clicked.connect(self._apply_mouse_settings)
        row_btns.addWidget(btn_apply_mouse)
        layout.addLayout(row_btns)
        return tab

    # --- 3. Headset Tab ---

    def _create_headset_tab(self) -> QWidget:
        tab = QWidget()
        layout = QVBoxLayout(tab)
        layout.setContentsMargins(12, 12, 12, 12)
        layout.setSpacing(12)

        form = QFormLayout()
        form.setSpacing(10)

        self.lbl_hs_driver = QLabel("Protocollo Razer 2.4G / USB-C + PipeWire")
        form.addRow("Integrazione:", self.lbl_hs_driver)

        self.lbl_hs_bat_detail = QLabel("--")
        form.addRow("Batteria Cuffie:", self.lbl_hs_bat_detail)

        self.lbl_hs_audio = QLabel("Rilevamento PipeWire in corso...")
        form.addRow("Audio di Sistema:", self.lbl_hs_audio)

        layout.addLayout(form)
        layout.addStretch()

        row_btns = QHBoxLayout()
        btn_mixer = QPushButton("Apri Controllo Volume (Mixer)")
        btn_mixer.setMinimumHeight(32)
        btn_mixer.clicked.connect(self._open_system_mixer)
        row_btns.addWidget(btn_mixer)
        layout.addLayout(row_btns)
        return tab

    # --- 4. Settings Tab ---

    def _create_settings_tab(self) -> QWidget:
        tab = QWidget()
        layout = QVBoxLayout(tab)
        layout.setContentsMargins(12, 12, 12, 12)
        layout.setSpacing(12)

        form = QFormLayout()
        form.setSpacing(10)

        # Polling Interval
        self.spin_interval = QSpinBox()
        self.spin_interval.setRange(2, 60)
        self.spin_interval.setMinimumHeight(28)
        self.spin_interval.setSuffix(" sec")
        self.spin_interval.valueChanged.connect(self._on_poll_interval_changed)
        form.addRow("Intervallo aggiornamento batteria:", self.spin_interval)

        # Low battery notifications
        low_bat_row = QWidget()
        h_lb = QHBoxLayout(low_bat_row)
        h_lb.setContentsMargins(0, 0, 0, 0)
        h_lb.setSpacing(8)
        self.chk_low_bat = QCheckBox("Avvisa sotto il")
        self.chk_low_bat.toggled.connect(self._on_low_bat_toggled)
        self.spin_low_bat_threshold = QSpinBox()
        self.spin_low_bat_threshold.setRange(5, 50)
        self.spin_low_bat_threshold.setSuffix("%")
        self.spin_low_bat_threshold.setFixedWidth(76)
        self.spin_low_bat_threshold.setMinimumHeight(28)
        self.spin_low_bat_threshold.valueChanged.connect(self._on_low_bat_threshold_changed)
        h_lb.addWidget(self.chk_low_bat)
        h_lb.addWidget(self.spin_low_bat_threshold)
        h_lb.addStretch()
        form.addRow("Notifica batteria scarica:", low_bat_row)

        # Daemon status row
        daemon_row = QWidget()
        h_dm = QHBoxLayout(daemon_row)
        h_dm.setContentsMargins(0, 0, 0, 0)
        self.lbl_daemon_status = QLabel("Verifica demone...")
        btn_reconnect = QPushButton("Avvia / Riconnetti")
        btn_reconnect.setMinimumHeight(28)
        btn_reconnect.clicked.connect(self._on_reconnect_daemon)
        h_dm.addWidget(self.lbl_daemon_status, stretch=1)
        h_dm.addWidget(btn_reconnect)
        form.addRow("Servizio Background:", daemon_row)

        layout.addLayout(form)

        # Autostart checkbox
        self.chk_autostart = QCheckBox("Avvia automaticamente il demone all'accesso (systemd / XDG)")
        self.chk_autostart.toggled.connect(self._on_autostart_toggled)
        layout.addWidget(self.chk_autostart)

        lbl_hint = QLabel(
            "💡 <b>Architettura leggera (IPC):</b>\n"
            "Il demone nativo Rust <code>gear-daemon</code> gestisce tray, batterie, notifiche, profili "
            "ed effetti per-tasto in ~5 MB di RAM. Chiudendo questa finestra il demone continua a "
            "lavorare in background senza consumare risorse."
        )
        lbl_hint.setWordWrap(True)
        layout.addWidget(lbl_hint)

        layout.addStretch()

        btn_udev = QPushButton("Installa / Verifica Regole udev Hardware")
        btn_udev.setMinimumHeight(32)
        btn_udev.clicked.connect(self._trigger_udev_install)
        layout.addWidget(btn_udev)

        return tab

    # --- UI Data Sync ---

    def _load_ui_from_config(self):
        # 1. Managed devices checkboxes
        managed = self.config.get("managed_devices", ["logitech_g515", "razer_deathadder", "razer_blackshark"])
        for chk, dev_id in (
            (self.chk_kb, "logitech_g515"),
            (self.chk_mouse, "razer_deathadder"),
            (self.chk_hs, "razer_blackshark"),
        ):
            chk.blockSignals(True)
            chk.setChecked(dev_id in managed)
            chk.blockSignals(False)

        # 2. Profiles combobox
        self._sync_profiles_combo()

        # 3. Keyboard config
        g_cfg = self.config.get("g515", {})
        eff_raw = (g_cfg.get("effect") or "static").lower()
        eff_key = EFFECT_ALIASES.get(eff_raw, "static")

        color = normalize_hex(g_cfg.get("color", "#00B8FC"), "#00B8FC")
        reactive_color = normalize_hex(g_cfg.get("reactive_color", "#FF8800"), "#FF8800")
        duration_ms = int(g_cfg.get("reactive_duration_ms", 400))
        fade_in_ms = int(g_cfg.get("reactive_fade_in_ms", 200))
        fade_out_ms = int(g_cfg.get("reactive_fade_out_ms", 550))
        bri = int(g_cfg.get("brightness", 100))
        react_bri = int(g_cfg.get("reactive_brightness", 100))
        speed = int(g_cfg.get("speed", 5))
        direction = g_cfg.get("direction", "Da Sinistra a Destra")

        if bri > 0:
            self._last_active_bri = bri

        self.input_kb_hex.setText(color)
        self.btn_color_sample.setIcon(make_color_icon(color, 20))
        self.input_kb_reactive_hex.setText(reactive_color)
        self.btn_reactive_sample.setIcon(make_color_icon(reactive_color, 20))

        self.slider_kb_fade_in.blockSignals(True)
        self.spin_kb_fade_in.blockSignals(True)
        self.slider_kb_fade_in.setValue(max(0, min(1500, fade_in_ms)))
        self.spin_kb_fade_in.setValue(max(0, min(1500, fade_in_ms)))
        self.slider_kb_fade_in.blockSignals(False)
        self.spin_kb_fade_in.blockSignals(False)

        self.slider_kb_duration.blockSignals(True)
        self.spin_kb_duration.blockSignals(True)
        self.slider_kb_duration.setValue(max(0, min(5000, duration_ms)))
        self.spin_kb_duration.setValue(max(0, min(5000, duration_ms)))
        self.slider_kb_duration.blockSignals(False)
        self.spin_kb_duration.blockSignals(False)

        self.slider_kb_fade_out.blockSignals(True)
        self.spin_kb_fade_out.blockSignals(True)
        self.slider_kb_fade_out.setValue(max(0, min(3000, fade_out_ms)))
        self.spin_kb_fade_out.setValue(max(0, min(3000, fade_out_ms)))
        self.slider_kb_fade_out.blockSignals(False)
        self.spin_kb_fade_out.blockSignals(False)

        self.slider_kb_bri.blockSignals(True)
        self.slider_kb_bri.setValue(max(0, min(100, bri)))
        self.slider_kb_bri.blockSignals(False)
        self.lbl_kb_bri_val.setText(f"{max(0, min(100, bri))}%")

        self.slider_kb_react_bri.blockSignals(True)
        self.slider_kb_react_bri.setValue(max(1, min(100, react_bri)))
        self.slider_kb_react_bri.blockSignals(False)
        self.lbl_kb_react_bri_val.setText(f"{max(1, min(100, react_bri))}%")

        self.spin_kb_speed.setValue(max(1, min(10, speed)))

        d_idx = self.combo_kb_dir.findText(direction)
        if d_idx >= 0:
            self.combo_kb_dir.setCurrentIndex(d_idx)

        eff_idx = EFFECT_KEY_TO_INDEX.get(eff_key, 0)
        self.combo_kb_effect.blockSignals(True)
        self.combo_kb_effect.setCurrentIndex(eff_idx)
        self.combo_kb_effect.blockSignals(False)
        self._update_kb_rows_visibility(eff_key)

        # 4. Mouse config
        m_cfg = self.config.get("deathadder", {})
        dpi = int(m_cfg.get("dpi", 1000))
        self._set_mouse_dpi(dpi)
        poll = f"{m_cfg.get('poll_rate', 1000)} Hz"
        p_idx = self.combo_poll.findText(poll)
        if p_idx >= 0:
            self.combo_poll.setCurrentIndex(p_idx)

        # 5. General settings
        gen = self.config.get("general", {})
        self.spin_interval.blockSignals(True)
        self.spin_interval.setValue(max(2, min(60, int(gen.get("poll_interval_sec", 5)))))
        self.spin_interval.blockSignals(False)

        low_notify = bool(gen.get("low_battery_notify", True))
        low_thresh = max(5, min(50, int(gen.get("low_battery_threshold", 20))))
        self.chk_low_bat.blockSignals(True)
        self.chk_low_bat.setChecked(low_notify)
        self.chk_low_bat.blockSignals(False)
        self.spin_low_bat_threshold.blockSignals(True)
        self.spin_low_bat_threshold.setValue(low_thresh)
        self.spin_low_bat_threshold.setEnabled(low_notify)
        self.spin_low_bat_threshold.blockSignals(False)

        self.chk_autostart.blockSignals(True)
        self.chk_autostart.setChecked(is_autostart_enabled())
        self.chk_autostart.blockSignals(False)

    def _sync_profiles_combo(self):
        profiles = self.config.get("profiles") or []
        active = self.config.get("active_profile")
        current_text = self.combo_profiles.currentText()

        self.combo_profiles.blockSignals(True)
        self.combo_profiles.clear()
        for prof in profiles:
            name = prof.get("name", "")
            if name:
                self.combo_profiles.addItem(name)

        if active:
            idx = self.combo_profiles.findText(active)
            if idx >= 0:
                self.combo_profiles.setCurrentIndex(idx)
        elif current_text:
            idx = self.combo_profiles.findText(current_text)
            if idx >= 0:
                self.combo_profiles.setCurrentIndex(idx)

        has_profs = self.combo_profiles.count() > 0
        self.btn_prof_apply.setEnabled(has_profs)
        self.btn_prof_delete.setEnabled(has_profs)
        self.combo_profiles.blockSignals(False)

    def _refresh_all_devices(self, force_hw: bool = False):
        try:
            cmd = "refresh" if force_hw else "get_config"
            resp = self._ipc_call({"cmd": cmd}, timeout=3.0)
            if resp and resp.get("success"):
                if resp.get("summary"):
                    self._update_overview_from_daemon(resp["summary"])
                if resp.get("config"):
                    new_cfg = resp["config"]
                    new_active = new_cfg.get("active_profile")
                    # If the user switched profile externally (e.g. from the system tray),
                    # synchronize the GUI fields immediately without clobbering manual edits.
                    if new_active != self._last_synced_profile:
                        self.config = new_cfg
                        self._last_synced_profile = new_active
                        self._load_ui_from_config()
                    else:
                        self.config["profiles"] = new_cfg.get("profiles", self.config.get("profiles", []))
                        self.config["managed_devices"] = new_cfg.get(
                            "managed_devices", self.config.get("managed_devices", [])
                        )
                if force_hw:
                    self.status_bar.showMessage("Stato periferiche aggiornato ✓", 3000)
            else:
                self.status_bar.showMessage("⚠️ gear-daemon non risponde. Usa 'Avvia / Riconnetti' in Impostazioni.", 4000)
        except Exception as e:
            logger.debug("Error during refresh: %s", e)

    def _update_overview_from_daemon(self, summary: dict):
        devices = {d.get("id"): d for d in summary.get("devices", [])}

        # 1. Logitech G515
        kb = devices.get("logitech_g515")
        if kb:
            bat = kb.get("battery", {})
            pct = bat.get("percentage")
            status = bat.get("status", "--")
            if pct is not None:
                self.pbar_kb.setValue(pct)
                chg = " ⚡" if bat.get("is_charging") else ""
                self.pbar_kb.setFormat(f"{pct}%{chg}")
                self.lbl_kb_status.setText(f"{kb.get('connection_info', '')} ({status})")
            else:
                self.pbar_kb.setValue(0)
                self.pbar_kb.setFormat("--")
                self.lbl_kb_status.setText(status)

        # 2. Razer DeathAdder
        mouse = devices.get("razer_deathadder")
        if mouse:
            bat = mouse.get("battery", {})
            pct = bat.get("percentage")
            status = bat.get("status", "--")
            if pct is not None:
                self.pbar_mouse.setValue(pct)
                chg = " ⚡" if bat.get("is_charging") else ""
                self.pbar_mouse.setFormat(f"{pct}%{chg}")
                self.lbl_mouse_status.setText(f"{mouse.get('connection_info', '')} ({status})")
            else:
                self.pbar_mouse.setValue(0)
                self.pbar_mouse.setFormat("--")
                self.lbl_mouse_status.setText(status)
            extra = mouse.get("extra_info")
            if extra:
                self.lbl_mouse_backend.setText(f"OpenRazer — {extra}")

        # 3. Razer BlackShark
        hs = devices.get("razer_blackshark")
        if hs:
            bat = hs.get("battery", {})
            pct = bat.get("percentage")
            status = bat.get("status", "--")
            if pct is not None:
                self.pbar_hs.setValue(pct)
                chg = " ⚡" if bat.get("is_charging") else ""
                self.pbar_hs.setFormat(f"{pct}%{chg}")
                self.lbl_hs_status.setText(f"{hs.get('connection_info', '')} ({status})")
                self.lbl_hs_bat_detail.setText(f"{pct}%{chg} ({status})")
            else:
                self.pbar_hs.setValue(0)
                self.pbar_hs.setFormat("--")
                self.lbl_hs_status.setText(status)
                self.lbl_hs_bat_detail.setText(status)
            extra = hs.get("extra_info")
            if extra:
                self.lbl_hs_audio.setText(f"PipeWire: {extra}")
            else:
                self.lbl_hs_audio.setText("Dispositivo audio rilevato" if hs.get("is_connected") else "Non connesso")

    # --- Overview & Profiles Handlers ---

    def _on_device_managed_toggled(self, dev_id: str, managed: bool):
        resp = self._ipc_call({"cmd": "manage", "device_id": dev_id, "state": managed}, timeout=2.5)
        if resp and resp.get("config"):
            self.config = resp["config"]
        self.status_bar.showMessage(
            f"Periferica {dev_id}: {'gestita' if managed else 'non gestita'}.", 4000
        )

    def _on_apply_profile(self):
        name = self.combo_profiles.currentText().strip()
        if not name:
            return
        resp = self._ipc_call({"cmd": "apply_profile", "name": name}, timeout=4.0)
        if resp and resp.get("success"):
            if resp.get("config"):
                self.config = resp["config"]
                self._last_synced_profile = self.config.get("active_profile")
                self._load_ui_from_config()
            if resp.get("summary"):
                self._update_overview_from_daemon(resp["summary"])
            self.status_bar.showMessage(f"🎨 {resp.get('message', 'Profilo applicato')} ✓", 5000)
        else:
            msg = resp.get("message") if resp else "Demone non raggiungibile"
            self.status_bar.showMessage(f"⚠️ {msg}", 5000)

    def _on_save_profile(self):
        suggested = self.config.get("active_profile") or self.combo_profiles.currentText() or ""
        name, ok = QInputDialog.getText(
            self,
            "Salva Profilo",
            "Nome del profilo (salva le impostazioni correnti di tastiera e mouse):",
            text=suggested,
        )
        if not ok or not name.strip():
            return
        name = name.strip()

        # Sync current UI keyboard & mouse fields to daemon before snapshotting into a profile
        self._send_kb_ipc_from_ui()
        dpi = self.spin_dpi.value()
        poll_str = self.combo_poll.currentText().replace(" Hz", "")
        poll_rate = int(poll_str) if poll_str.isdigit() else 1000
        self._ipc_call({"cmd": "mouse_dpi", "dpi": dpi}, timeout=2.0)
        self._ipc_call({"cmd": "mouse_poll_rate", "rate": poll_rate}, timeout=2.0)

        resp = self._ipc_call({"cmd": "save_profile", "name": name}, timeout=3.0)
        if resp and resp.get("success"):
            if resp.get("config"):
                self.config = resp["config"]
                self._last_synced_profile = self.config.get("active_profile")
                self._sync_profiles_combo()
            self.status_bar.showMessage(f"💾 Profilo '{name}' salvato ✓", 5000)
        else:
            msg = resp.get("message") if resp else "Demone non raggiungibile"
            self.status_bar.showMessage(f"⚠️ {msg}", 5000)

    def _on_delete_profile(self):
        name = self.combo_profiles.currentText().strip()
        if not name:
            return
        reply = QMessageBox.question(
            self,
            "Elimina Profilo",
            f"Eliminare definitivamente il profilo '{name}'?",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
        )
        if reply != QMessageBox.StandardButton.Yes:
            return

        resp = self._ipc_call({"cmd": "delete_profile", "name": name}, timeout=3.0)
        if resp and resp.get("success"):
            if resp.get("config"):
                self.config = resp["config"]
                self._last_synced_profile = self.config.get("active_profile")
                self._sync_profiles_combo()
            self.status_bar.showMessage(f"🗑️ Profilo '{name}' eliminato.", 4000)
        else:
            msg = resp.get("message") if resp else "Demone non raggiungibile"
            self.status_bar.showMessage(f"⚠️ {msg}", 5000)

    # --- Keyboard Handlers ---

    def _get_kb_effect_key(self) -> str:
        idx = self.combo_kb_effect.currentIndex()
        if 0 <= idx < len(KEYBOARD_EFFECTS):
            return KEYBOARD_EFFECTS[idx][0]
        return "static"

    def _set_kb_color(self, hex_code: str):
        try:
            norm = normalize_hex(hex_code, "#00B8FC")
            self.input_kb_hex.setText(norm)
            self.btn_color_sample.setIcon(make_color_icon(norm, 20))
            if self._get_kb_effect_key() == "off":
                self.combo_kb_effect.setCurrentIndex(EFFECT_KEY_TO_INDEX["static"])
                if self.slider_kb_bri.value() == 0:
                    restored = self._last_active_bri or 100
                    self.slider_kb_bri.setValue(restored)
        except Exception as e:
            logger.error("Error setting kb color: %s", e)

    def _set_kb_reactive_color(self, hex_code: str):
        try:
            norm = normalize_hex(hex_code, "#FF8800")
            self.input_kb_reactive_hex.setText(norm)
            self.btn_reactive_sample.setIcon(make_color_icon(norm, 20))
        except Exception as e:
            logger.error("Error setting kb reactive color: %s", e)

    def _pick_kb_color(self):
        try:
            initial = QColor(self.input_kb_hex.text())
            col = QColorDialog.getColor(initial, self, "Scegli Colore Base LED")
            if col.isValid():
                self._set_kb_color(col.name().upper())
        except Exception as e:
            logger.error("Error picking kb color: %s", e)

    def _pick_kb_reactive_color(self):
        try:
            initial = QColor(self.input_kb_reactive_hex.text())
            col = QColorDialog.getColor(initial, self, "Scegli Colore al Tocco / Onda")
            if col.isValid():
                self._set_kb_reactive_color(col.name().upper())
        except Exception as e:
            logger.error("Error picking kb reactive color: %s", e)

    def _on_kb_hex_edited(self, text: str):
        s = text.strip()
        if not s.startswith("#"):
            s = "#" + s
        if len(s) in (4, 7) and QColor(s).isValid():
            self.btn_color_sample.setIcon(make_color_icon(s, 20))

    def _on_kb_reactive_hex_edited(self, text: str):
        s = text.strip()
        if not s.startswith("#"):
            s = "#" + s
        if len(s) in (4, 7) and QColor(s).isValid():
            self.btn_reactive_sample.setIcon(make_color_icon(s, 20))

    def _on_kb_bri_changed(self, val: int):
        self.lbl_kb_bri_val.setText(f"{val}%")
        if val > 0:
            self._last_active_bri = val

    def _apply_fade_preset(self, fade_in_ms: int, hold_ms: int, fade_out_ms: int):
        self.spin_kb_fade_in.setValue(fade_in_ms)
        self.spin_kb_duration.setValue(hold_ms)
        self.spin_kb_fade_out.setValue(fade_out_ms)

    def _update_kb_rows_visibility(self, eff: str):
        has_base_color = eff in ("static", "reactive", "reactive_rainbow", "ripple", "heatmap", "breathe")
        has_react_color = eff in ("reactive", "ripple")
        has_base_bri = eff != "off"
        has_react_bri = eff in PER_KEY_EFFECTS
        has_fade = eff in ("reactive", "reactive_rainbow")
        has_speed = eff in ("ripple", "heatmap", "breathe", "cycle", "wave")
        has_dir = eff == "wave"

        self.kb_form.setRowVisible(self.widget_color, has_base_color)
        self.kb_form.setRowVisible(self.widget_presets, has_base_color)
        self.kb_form.setRowVisible(self.widget_reactive_color, has_react_color)
        self.kb_form.setRowVisible(self.widget_reactive_presets, has_react_color)
        self.kb_form.setRowVisible(self.widget_bri, has_base_bri)
        self.kb_form.setRowVisible(self.widget_reactive_bri, has_react_bri)
        self.kb_form.setRowVisible(self.widget_fade_presets, has_fade)
        self.kb_form.setRowVisible(self.widget_fade_in, has_fade)
        self.kb_form.setRowVisible(self.widget_reactive_duration, has_fade)
        self.kb_form.setRowVisible(self.widget_fade_out, has_fade)
        self.kb_form.setRowVisible(self.spin_kb_speed, has_speed)
        self.kb_form.setRowVisible(self.combo_kb_dir, has_dir)

        self.lbl_kb_bri.setText("Luminosità Base:" if eff in PER_KEY_EFFECTS else "Luminosità:")
        self.lbl_reactive_color.setText("Colore Onda Ripple:" if eff == "ripple" else "Colore al Tocco:")
        if eff == "heatmap":
            self.lbl_kb_speed.setText("Raffreddamento (1-10):")
        elif eff == "ripple":
            self.lbl_kb_speed.setText("Velocità Ripple (1-10):")
        else:
            self.lbl_kb_speed.setText("Velocità Effetto (1-10):")

    def _on_kb_effect_changed(self, _idx: int):
        try:
            eff = self._get_kb_effect_key()
            self._update_kb_rows_visibility(eff)
            # When switching away from "off" to a firmware effect while brightness is 0, restore it
            if eff not in ("off",) and eff not in PER_KEY_EFFECTS and self.slider_kb_bri.value() == 0:
                restored = self._last_active_bri or 100
                self.slider_kb_bri.setValue(restored)
        except Exception as e:
            logger.error("Error on kb effect changed: %s", e)

    def _send_kb_ipc_from_ui(self) -> Optional[Dict[str, Any]]:
        self.spin_kb_fade_in.interpretText()
        self.spin_kb_duration.interpretText()
        self.spin_kb_fade_out.interpretText()
        self.spin_kb_speed.interpretText()

        eff = self._get_kb_effect_key()
        if eff == "off":
            return self._ipc_call({"cmd": "keyboard_off"}, timeout=3.5)

        color = normalize_hex(self.input_kb_hex.text(), "#00B8FC")
        self.input_kb_hex.setText(color)
        self.btn_color_sample.setIcon(make_color_icon(color, 20))

        reactive_color = normalize_hex(self.input_kb_reactive_hex.text(), "#FF8800")
        self.input_kb_reactive_hex.setText(reactive_color)
        self.btn_reactive_sample.setIcon(make_color_icon(reactive_color, 20))

        fade_in_ms = self.spin_kb_fade_in.value()
        duration_ms = self.spin_kb_duration.value()
        fade_out_ms = self.spin_kb_fade_out.value()
        bri = self.slider_kb_bri.value()
        react_bri = self.slider_kb_react_bri.value()

        # Firmware effects require brightness > 0 (per-key effects allow 0% dark base!)
        if bri == 0 and eff not in PER_KEY_EFFECTS:
            bri = self._last_active_bri or 100
            self.slider_kb_bri.setValue(bri)

        speed = self.spin_kb_speed.value()
        direction = self.combo_kb_dir.currentText()

        return self._ipc_call(
            {
                "cmd": "keyboard_effect",
                "effect": eff,
                "color": color,
                "reactive_color": reactive_color,
                "reactive_duration_ms": duration_ms,
                "reactive_fade_in_ms": fade_in_ms,
                "reactive_fade_out_ms": fade_out_ms,
                "brightness": bri,
                "reactive_brightness": react_bri,
                "speed": speed,
                "direction": direction,
            },
            timeout=4.0,
        )

    def _apply_kb_lighting(self):
        try:
            resp = self._send_kb_ipc_from_ui()
            if resp and resp.get("success"):
                if resp.get("config"):
                    self.config = resp["config"]
                    self._last_synced_profile = self.config.get("active_profile")
                if resp.get("summary"):
                    self._update_overview_from_daemon(resp["summary"])
                self.status_bar.showMessage(f"✨ {resp.get('message', 'Effetto applicato')} ✓", 5000)
            else:
                msg = resp.get("message") if resp else "gear-daemon non raggiungibile"
                self.status_bar.showMessage(f"⚠️ {msg}", 5000)
        except Exception as e:
            logger.error("Errore durante apply_kb_lighting: %s", e)
            self.status_bar.showMessage("⚠️ Errore durante l'invio alla tastiera.", 5000)

    def _turn_off_kb_lighting(self):
        try:
            cur_bri = self.slider_kb_bri.value()
            if cur_bri > 0:
                self._last_active_bri = cur_bri

            resp = self._ipc_call({"cmd": "keyboard_off"}, timeout=3.5)
            self.slider_kb_bri.blockSignals(True)
            self.slider_kb_bri.setValue(0)
            self.slider_kb_bri.blockSignals(False)
            self.lbl_kb_bri_val.setText("0%")

            off_idx = EFFECT_KEY_TO_INDEX["off"]
            self.combo_kb_effect.blockSignals(True)
            self.combo_kb_effect.setCurrentIndex(off_idx)
            self.combo_kb_effect.blockSignals(False)
            self._update_kb_rows_visibility("off")

            if resp and resp.get("config"):
                self.config = resp["config"]
                self._last_synced_profile = self.config.get("active_profile")
            if resp and resp.get("summary"):
                self._update_overview_from_daemon(resp["summary"])
            self.status_bar.showMessage("🌑 LED tastiera spenti ✓", 4000)
        except Exception as e:
            logger.error("Errore durante lo spegnimento LED: %s", e)
            self.status_bar.showMessage(f"Avviso: {e}", 5000)

    def _save_kb_defaults(self):
        try:
            resp = self._send_kb_ipc_from_ui()
            if self.config.get("general", {}).get("autostart", True) and not is_autostart_enabled():
                set_autostart_enabled(True)
                self.chk_autostart.blockSignals(True)
                self.chk_autostart.setChecked(True)
                self.chk_autostart.blockSignals(False)

            if resp and resp.get("success"):
                if resp.get("config"):
                    self.config = resp["config"]
                    self._last_synced_profile = self.config.get("active_profile")
                if resp.get("summary"):
                    self._update_overview_from_daemon(resp["summary"])
                self.status_bar.showMessage(
                    f"💾 Predefinito salvato e attivato ({resp.get('message', '')}) ✓", 5000
                )
            else:
                msg = resp.get("message") if resp else "gear-daemon non raggiungibile"
                self.status_bar.showMessage(f"⚠️ {msg}", 5000)
        except Exception as e:
            logger.error("Errore save_kb_defaults: %s", e)
            self.status_bar.showMessage("⚠️ Errore nel salvataggio della configurazione.", 5000)

    # --- Mouse Handlers ---

    def _set_mouse_dpi(self, dpi: int):
        self.slider_dpi.blockSignals(True)
        self.spin_dpi.blockSignals(True)
        self.slider_dpi.setValue(min(dpi, 16000))
        self.spin_dpi.setValue(dpi)
        self.slider_dpi.blockSignals(False)
        self.spin_dpi.blockSignals(False)

    def _on_mouse_slider_dpi_changed(self, val: int):
        self.spin_dpi.blockSignals(True)
        self.spin_dpi.setValue(val)
        self.spin_dpi.blockSignals(False)

    def _on_mouse_spin_dpi_changed(self, val: int):
        self.slider_dpi.blockSignals(True)
        self.slider_dpi.setValue(min(val, 16000))
        self.slider_dpi.blockSignals(False)

    def _apply_mouse_settings(self):
        try:
            self.spin_dpi.interpretText()
            dpi = self.spin_dpi.value()
            poll_str = self.combo_poll.currentText().replace(" Hz", "")
            poll_rate = int(poll_str) if poll_str.isdigit() else 1000

            r1 = self._ipc_call({"cmd": "mouse_dpi", "dpi": dpi}, timeout=3.0)
            r2 = self._ipc_call({"cmd": "mouse_poll_rate", "rate": poll_rate}, timeout=3.0)
            ok = bool((r1 and r1.get("success")) or (r2 and r2.get("success")))
            if r2 and r2.get("config"):
                self.config = r2["config"]
                self._last_synced_profile = self.config.get("active_profile")
            if r2 and r2.get("summary"):
                self._update_overview_from_daemon(r2["summary"])

            if ok:
                self.status_bar.showMessage(f"🖱️ Mouse: DPI={dpi}, Polling={poll_rate} Hz applicati ✓", 4000)
            else:
                self.status_bar.showMessage("⚠️ Impossibile applicare le impostazioni al mouse.", 4000)
        except Exception as e:
            logger.exception("Error applying mouse settings: %s", e)
            self.status_bar.showMessage(f"Errore mouse: {e}", 5000)

    # --- Headset Handlers ---

    def _open_system_mixer(self):
        tools = ["pavucontrol", "kcmshell6 kcm_pulseaudio", "gnome-control-center sound"]
        for t in tools:
            cmd = t.split()[0]
            if shutil.which(cmd):
                try:
                    subprocess.Popen(t.split())
                    return
                except Exception:
                    pass
        QMessageBox.information(self, "Mixer", "Nessun mixer grafico rilevato.")

    # --- Settings Handlers ---

    def _on_poll_interval_changed(self, val: int):
        self.poll_timer.setInterval(max(2, val) * 1000)
        resp = self._ipc_call({"cmd": "update_general", "poll_interval_sec": val}, timeout=2.5)
        if resp and resp.get("config"):
            self.config = resp["config"]

    def _on_low_bat_toggled(self, checked: bool):
        self.spin_low_bat_threshold.setEnabled(checked)
        resp = self._ipc_call({"cmd": "update_general", "low_battery_notify": checked}, timeout=2.5)
        if resp and resp.get("config"):
            self.config = resp["config"]
        self.status_bar.showMessage(
            "Notifiche batteria scarica abilitate ✓" if checked else "Notifiche batteria scarica disabilitate.",
            3500,
        )

    def _on_low_bat_threshold_changed(self, val: int):
        resp = self._ipc_call({"cmd": "update_general", "low_battery_threshold": val}, timeout=2.5)
        if resp and resp.get("config"):
            self.config = resp["config"]

    def _on_autostart_toggled(self, checked: bool):
        set_autostart_enabled(checked)
        resp = self._ipc_call({"cmd": "update_general", "autostart": checked}, timeout=2.5)
        if resp and resp.get("config"):
            self.config = resp["config"]
        self.status_bar.showMessage(
            "Autostart abilitato ✓" if checked else "Autostart disabilitato.", 4000
        )

    def _on_reconnect_daemon(self):
        self._daemon_connected = ensure_daemon_running(wait_sec=3.0)
        self._update_daemon_badge()
        if self._daemon_connected:
            self._refresh_all_devices(force_hw=True)
            self.status_bar.showMessage("✅ Connesso a gear-daemon.", 4000)
        else:
            self.status_bar.showMessage("❌ Impossibile avviare gear-daemon.", 5000)

    def _trigger_udev_install(self):
        reply = QMessageBox.question(
            self,
            "Regole udev",
            "Verrà richiesta l'autenticazione per verificare/ricaricare le regole udev.\nProcedere?",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
        )
        if reply == QMessageBox.StandardButton.Yes:
            candidates = (
                "/usr/share/gear-manager/install-udev.sh",
                os.path.join(os.path.dirname(os.path.dirname(__file__)), "install-udev.sh"),
            )
            script = next((p for p in candidates if os.path.exists(p)), None)
            cmd = ["pkexec", "bash", script] if script else ["pkexec", "gear-ctl", "permissions", "--install"]
            try:
                subprocess.Popen(cmd)
            except Exception as e:
                QMessageBox.critical(self, "Errore", f"Impossibile eseguire pkexec: {e}")


def main():
    def exception_hook(exctype, value, tb):
        logger.error("Eccezione non gestita nella GUI:", exc_info=(exctype, value, tb))

    sys.excepthook = exception_hook

    app = QApplication(sys.argv)
    app.setApplicationName("Gear Manager")
    app.setDesktopFileName("gear-manager.desktop")

    win = GearMainWindow()
    win.show()
    sys.exit(app.exec())


if __name__ == "__main__":
    main()
