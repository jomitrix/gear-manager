"""PyQt6 Graphical User Interface for Gear Manager.

Clean, lightweight native interface adapting seamlessly to the user's
desktop environment theme (KDE Breeze, GNOME, etc.).
"""

import os
import shutil
import subprocess
import sys
import time
from typing import Dict, Optional

from PyQt6.QtCore import Qt, QTimer
from PyQt6.QtGui import QAction, QColor, QIcon, QPixmap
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
    QLabel,
    QLineEdit,
    QMainWindow,
    QMessageBox,
    QProgressBar,
    QPushButton,
    QSlider,
    QSpinBox,
    QStyle,
    QSystemTrayIcon,
    QTabWidget,
    QVBoxLayout,
    QWidget,
)

from .config import is_autostart_enabled, load_config, save_config, set_autostart_enabled
from .constants import COLOR_PRESETS, WAVE_DIRECTIONS
from .manager import DeviceManager


def is_daemon_running() -> bool:
    """Check if the ultra-lightweight Rust gear-daemon is alive."""
    runtime_dir = os.environ.get("XDG_RUNTIME_DIR")
    sock_path = os.path.join(runtime_dir, "gear-manager.sock") if runtime_dir else f"/tmp/gear-manager-{os.getuid()}.sock"
    if os.path.exists(sock_path):
        import socket
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
                s.settimeout(0.3)
                s.connect(sock_path)
                return True
        except Exception:
            return False
    return False


class GearMainWindow(QMainWindow):
    """Main window adapting to the user's native desktop environment theme."""

    def __init__(self):
        super().__init__()
        self.manager = DeviceManager()
        self.config = self.manager.config

        self.setWindowTitle("Gear Manager")
        self.resize(640, 520)
        self.setMinimumSize(620, 500)

        # Assets & App Icon
        icon_path = os.path.join(os.path.dirname(__file__), "assets", "icon.svg")
        if os.path.exists(icon_path):
            self.app_icon = QIcon(icon_path)
            self.setWindowIcon(self.app_icon)
        else:
            self.app_icon = self.style().standardIcon(QStyle.StandardPixmap.SP_ComputerIcon)

        # State tracking
        self._last_active_bri = self.config.get("g515", {}).get("brightness", 100) or 100

        # System Tray Icon setup
        self._setup_tray()

        # UI Build using standard native widgets
        self._build_ui()
        self._load_ui_from_config()

        # Periodic background refresh (checks state and waking devices every 3 seconds)
        self.poll_timer = QTimer(self)
        self.poll_timer.timeout.connect(self._refresh_all_devices)
        poll_interval = self.config.get("general", {}).get("poll_interval_sec", 3)
        self.poll_timer.start(max(2, poll_interval) * 1000)

        # Initial refresh
        self._refresh_all_devices()

    # --- System Tray ---

    def _setup_tray(self):
        # If the lightweight Rust gear-daemon is running, it provides the system tray (SNI).
        if is_daemon_running():
            self.tray_icon = None
            return

        self.tray_icon = QSystemTrayIcon(self)
        self.tray_icon.setIcon(self.app_icon)
        self.tray_icon.setToolTip(self.manager.get_tray_tooltip())

        from PyQt6.QtWidgets import QMenu

        tray_menu = QMenu(self)

        title_action = QAction("⚡ Gear Manager", self)
        title_action.setEnabled(False)
        tray_menu.addAction(title_action)
        tray_menu.addSeparator()

        self.tray_status_action = QAction(self.manager.get_tray_short_text(), self)
        self.tray_status_action.setEnabled(False)
        tray_menu.addAction(self.tray_status_action)
        tray_menu.addSeparator()

        open_action = QAction("Apri Finestra", self)
        open_action.triggered.connect(self.show_and_activate)
        tray_menu.addAction(open_action)

        refresh_action = QAction("Aggiorna Stato", self)
        refresh_action.triggered.connect(self._refresh_all_devices)
        tray_menu.addAction(refresh_action)

        tray_menu.addSeparator()
        quit_action = QAction("Esci", self)
        quit_action.triggered.connect(self._quit_application)
        tray_menu.addAction(quit_action)

        self.tray_icon.setContextMenu(tray_menu)
        self.tray_icon.activated.connect(self._on_tray_activated)
        self.tray_icon.show()

    def _on_tray_activated(self, reason):
        if not self.tray_icon:
            return
        if reason == QSystemTrayIcon.ActivationReason.Trigger:
            if self.isVisible():
                if self.isMinimized():
                    self.showNormal()
                    self.activateWindow()
                else:
                    self.hide()
            else:
                self.show_and_activate()

    def show_and_activate(self):
        self.show()
        self.showNormal()
        self.activateWindow()

    def closeEvent(self, event):
        """Minimize to tray only if running in standalone tray mode, otherwise exit to save RAM."""
        if self.tray_icon and self.tray_icon.isVisible() and "--tray" in sys.argv:
            self.hide()
            event.ignore()
        else:
            if self.tray_icon:
                self.tray_icon.hide()
            event.accept()
            QApplication.quit()

    def _quit_application(self):
        if self.tray_icon:
            self.tray_icon.hide()
        QApplication.quit()

    # --- UI Layout ---

    def _build_ui(self):
        central = QWidget(self)
        self.setCentralWidget(central)
        root_layout = QVBoxLayout(central)
        root_layout.setContentsMargins(12, 12, 12, 12)
        root_layout.setSpacing(10)

        # 1. Device Overview Box with Management Checkboxes & Battery Gauges
        overview_group = self._create_overview_section()
        root_layout.addWidget(overview_group)

        # 2. Native Tab Widget for Device Controls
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

        # Column headers
        lbl_h_dev = QLabel("<b>Periferica</b>")
        lbl_h_bat = QLabel("<b>Livello Batteria</b>")
        lbl_h_stat = QLabel("<b>Stato</b>")
        grid.addWidget(lbl_h_dev, 0, 0)
        grid.addWidget(lbl_h_bat, 0, 1)
        grid.addWidget(lbl_h_stat, 0, 2)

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

        # Refresh row
        btn_refresh = QPushButton("Aggiorna Stato Periferiche")
        btn_refresh.setMinimumHeight(28)
        btn_refresh.clicked.connect(self._refresh_all_devices)
        layout.addWidget(btn_refresh)

        return group

    def _on_device_managed_toggled(self, dev_id: str, managed: bool):
        self.manager.set_device_managed(dev_id, managed)
        self._update_tray()
        self.status_bar.showMessage(f"Periferica {dev_id}: {'gestita' if managed else 'non gestita'}.")

    # --- 1. Keyboard Tab ---

    def _create_keyboard_tab(self) -> QWidget:
        tab = QWidget()
        layout = QVBoxLayout(tab)
        layout.setContentsMargins(12, 12, 12, 12)
        layout.setSpacing(12)

        self.kb_form = QFormLayout()
        self.kb_form.setSpacing(10)

        # Effetto
        self.combo_kb_effect = QComboBox()
        self.combo_kb_effect.addItems(
            [
                "Statico (Colore fisso)",
                "Respiro (Breathing)",
                "Ciclo Colori (Rainbow)",
                "Onda (Color Wave)",
                "Spento (LED Off)",
            ]
        )
        self.combo_kb_effect.currentIndexChanged.connect(self._on_kb_effect_changed)
        self.kb_form.addRow("Effetto:", self.combo_kb_effect)

        # Colore
        self.widget_color = QWidget()
        row_color = QHBoxLayout(self.widget_color)
        row_color.setContentsMargins(0, 0, 0, 0)
        self.btn_color_sample = QPushButton()
        self.btn_color_sample.setFixedSize(28, 28)
        self.btn_color_sample.clicked.connect(self._pick_kb_color)

        self.input_kb_hex = QLineEdit("#00B8FC")
        self.input_kb_hex.setMaxLength(7)
        self.input_kb_hex.setFixedWidth(80)
        self.input_kb_hex.textEdited.connect(self._on_kb_hex_edited)

        btn_pick = QPushButton("Scegli Colore...")
        btn_pick.setMinimumHeight(28)
        btn_pick.clicked.connect(self._pick_kb_color)

        row_color.addWidget(self.btn_color_sample)
        row_color.addWidget(self.input_kb_hex)
        row_color.addWidget(btn_pick)
        row_color.addStretch()
        self.kb_form.addRow("Colore:", self.widget_color)

        # Quick preset colors row
        self.widget_presets = QWidget()
        row_presets = QHBoxLayout(self.widget_presets)
        row_presets.setContentsMargins(0, 0, 0, 0)
        for hex_val in ("#00B8FC", "#00FF88", "#FF0055", "#FF8800", "#AA00FF", "#FFFFFF"):
            btn_p = QPushButton()
            btn_p.setFixedSize(24, 24)
            pix = QPixmap(20, 20)
            pix.fill(QColor(hex_val))
            btn_p.setIcon(QIcon(pix))
            btn_p.setToolTip(hex_val)
            btn_p.clicked.connect(lambda checked, h=hex_val: self._set_kb_color(h))
            row_presets.addWidget(btn_p)
        row_presets.addStretch()
        self.kb_form.addRow("Preset Rapidi:", self.widget_presets)

        # Luminosità
        self.widget_bri = QWidget()
        row_bri = QHBoxLayout(self.widget_bri)
        row_bri.setContentsMargins(0, 0, 0, 0)
        self.slider_kb_bri = QSlider(Qt.Orientation.Horizontal)
        self.slider_kb_bri.setRange(0, 100)
        self.slider_kb_bri.setValue(100)
        self.slider_kb_bri.valueChanged.connect(self._on_kb_bri_changed)

        self.lbl_kb_bri_val = QLabel("100%")
        self.lbl_kb_bri_val.setFixedWidth(40)

        row_bri.addWidget(self.slider_kb_bri, stretch=1)
        row_bri.addWidget(self.lbl_kb_bri_val)
        self.kb_form.addRow("Luminosità:", self.widget_bri)

        # Velocità (per effetti dinamici: Respiro, Ciclo, Onda)
        self.spin_kb_speed = QSpinBox()
        self.spin_kb_speed.setRange(1, 10)
        self.spin_kb_speed.setValue(5)
        self.kb_form.addRow("Velocità Effetto (1-10):", self.spin_kb_speed)

        # Direzione Onda (solo per Onda)
        self.combo_kb_dir = QComboBox()
        self.combo_kb_dir.addItems(list(WAVE_DIRECTIONS.keys()))
        self.kb_form.addRow("Direzione Onda:", self.combo_kb_dir)

        layout.addLayout(self.kb_form)
        layout.addStretch()

        # Action Buttons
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

        layout.addLayout(row_btns)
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
        self.slider_dpi.setValue(800)
        self.slider_dpi.valueChanged.connect(self._on_mouse_slider_dpi_changed)

        self.spin_dpi = QSpinBox()
        self.spin_dpi.setRange(100, 26000)
        self.spin_dpi.setSingleStep(50)
        self.spin_dpi.setValue(800)
        self.spin_dpi.setSuffix(" DPI")
        self.spin_dpi.setFixedWidth(100)
        self.spin_dpi.valueChanged.connect(self._on_mouse_spin_dpi_changed)

        row_dpi.addWidget(self.slider_dpi, stretch=1)
        row_dpi.addWidget(self.spin_dpi)
        form.addRow("Risoluzione DPI:", row_dpi)

        # Preset DPI Buttons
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
        self.combo_poll.addItems(["125 Hz", "500 Hz", "1000 Hz"])
        self.combo_poll.setCurrentText("1000 Hz")
        form.addRow("Frequenza Polling:", self.combo_poll)

        # OpenRazer backend status
        self.lbl_mouse_backend = QLabel("OpenRazer: Connesso")
        form.addRow("Stato Driver:", self.lbl_mouse_backend)

        layout.addLayout(form)
        layout.addStretch()

        # Action Buttons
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

        self.lbl_hs_driver = QLabel("OpenRazer / Protocollo Razer 2.4G")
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
        self.spin_interval.setValue(self.config.get("general", {}).get("poll_interval_sec", 3))
        self.spin_interval.setSuffix(" sec")
        self.spin_interval.valueChanged.connect(self._on_poll_interval_changed)
        form.addRow("Intervallo aggiornamento batteria:", self.spin_interval)

        layout.addLayout(form)

        # Autostart checkbox
        self.chk_autostart = QCheckBox("Avvia automaticamente all'accesso (avvio nel vassoio)")
        self.chk_autostart.setChecked(is_autostart_enabled())
        self.chk_autostart.toggled.connect(self._on_autostart_toggled)
        layout.addWidget(self.chk_autostart)

        # Hint note
        lbl_hint = QLabel(
            "💡 <b>Vassoio di sistema (System Tray):</b>\n"
            "Passando il puntatore del mouse sopra l'icona nel tray, verrà mostrata\n"
            "la percentuale esatta di batteria di tutte le periferiche selezionate."
        )
        lbl_hint.setWordWrap(True)
        layout.addWidget(lbl_hint)

        layout.addStretch()

        # Udev rule helper
        btn_udev = QPushButton("Installa / Verifica Regole udev Hardware")
        btn_udev.setMinimumHeight(32)
        btn_udev.clicked.connect(self._trigger_udev_install)
        layout.addWidget(btn_udev)

        return tab

    # --- UI Data Sync & Events ---

    def _load_ui_from_config(self):
        # Managed devices checkboxes
        managed = self.config.get("managed_devices", ["logitech_g515", "razer_deathadder", "razer_blackshark"])
        self.chk_kb.setChecked("logitech_g515" in managed)
        self.chk_mouse.setChecked("razer_deathadder" in managed)
        self.chk_hs.setChecked("razer_blackshark" in managed)

        # Keyboard config
        g_cfg = self.config.get("g515", {})
        eff = g_cfg.get("effect", "static").lower()
        color = g_cfg.get("color", "#00B8FC")
        bri = g_cfg.get("brightness", 100)
        speed = g_cfg.get("speed", 5)
        direction = g_cfg.get("direction", "Da Sinistra a Destra")

        self._set_kb_color(color)
        self.slider_kb_bri.setValue(bri)
        self.lbl_kb_bri_val.setText(f"{bri}%")
        self.spin_kb_speed.setValue(speed)

        idx = self.combo_kb_dir.findText(direction)
        if idx >= 0:
            self.combo_kb_dir.setCurrentIndex(idx)

        # Effect selection
        effect_map = {
            "static": 0, "statico": 0, "color": 0,
            "breathe": 1, "respiro": 1, "pulse": 1,
            "cycle": 2, "ciclo": 2, "rainbow": 2, "spettro": 2, "ciclo colori": 2,
            "wave": 3, "onda": 3,
            "off": 4, "spento": 4,
        }
        eff_idx = effect_map.get(eff, 0)
        self.combo_kb_effect.setCurrentIndex(eff_idx)
        self._on_kb_effect_changed(eff_idx)

        # Mouse config
        m_cfg = self.config.get("deathadder", {})
        dpi = m_cfg.get("dpi", 800)
        self._set_mouse_dpi(dpi)
        poll = str(m_cfg.get("poll_rate", 1000)) + " Hz"
        p_idx = self.combo_poll.findText(poll)
        if p_idx >= 0:
            self.combo_poll.setCurrentIndex(p_idx)

    def _refresh_all_devices(self):
        try:
            self.manager.refresh_all()
            self._update_overview()
            self._update_tray()
            t_str = time.strftime("%H:%M:%S")
            self.status_bar.showMessage(f"Aggiornato alle {t_str}")
        except Exception as e:
            logger.debug("Error during refresh: %s", e)

    def _update_overview(self):
        # 1. Logitech G515
        kb = self.manager.get_device("logitech_g515")
        if kb:
            bat = kb.get_battery()
            if bat.percentage is not None:
                self.pbar_kb.setValue(bat.percentage)
                chg = " ⚡" if bat.is_charging else ""
                self.pbar_kb.setFormat(f"{bat.percentage}%{chg}")
                self.lbl_kb_status.setText(f"{kb.connection_info} ({bat.status})")
            else:
                self.pbar_kb.setValue(0)
                self.pbar_kb.setFormat("--")
                self.lbl_kb_status.setText(bat.status)

        # 2. Razer DeathAdder
        mouse = self.manager.get_device("razer_deathadder")
        if mouse:
            bat = mouse.get_battery()
            if bat.percentage is not None:
                self.pbar_mouse.setValue(bat.percentage)
                chg = " ⚡" if bat.is_charging else ""
                self.pbar_mouse.setFormat(f"{bat.percentage}%{chg}")
                self.lbl_mouse_status.setText(f"{mouse.connection_info} ({bat.status})")
            else:
                self.pbar_mouse.setValue(0)
                self.pbar_mouse.setFormat("--")
                self.lbl_mouse_status.setText(bat.status)

            # Sync DPI from hardware
            try:
                dpi_x, _ = mouse.get_dpi()
                if dpi_x > 0 and self.spin_dpi.value() != dpi_x:
                    self._set_mouse_dpi(dpi_x)
            except Exception:
                pass

        # 3. Razer BlackShark
        hs = self.manager.get_device("razer_blackshark")
        if hs:
            bat = hs.get_battery()
            if bat.percentage is not None:
                self.pbar_hs.setValue(bat.percentage)
                chg = " ⚡" if bat.is_charging else ""
                self.pbar_hs.setFormat(f"{bat.percentage}%{chg}")
                self.lbl_hs_status.setText(f"{hs.connection_info} ({bat.status})")
                self.lbl_hs_bat_detail.setText(f"{bat.percentage}%{chg} ({bat.status})")
            else:
                self.pbar_hs.setValue(0)
                self.pbar_hs.setFormat("--")
                self.lbl_hs_status.setText(bat.status)
                self.lbl_hs_bat_detail.setText(bat.status)

            # Audio info
            audio = hs.get_audio_info()
            vol = audio.get("volume")
            if vol is not None:
                self.lbl_hs_audio.setText(f"Volume PipeWire: {vol}%")
            else:
                self.lbl_hs_audio.setText("Uscita cuffie wireless presente")

    def _update_tray(self):
        if not self.tray_icon:
            return
        tooltip = self.manager.get_tray_tooltip()
        self.tray_icon.setToolTip(tooltip)
        short_txt = self.manager.get_tray_short_text()
        if hasattr(self, "tray_status_action"):
            self.tray_status_action.setText(short_txt)

    # --- Keyboard Handlers ---

    def _set_kb_color(self, hex_code: str):
        try:
            self.input_kb_hex.setText(hex_code)
            pix = QPixmap(20, 20)
            pix.fill(QColor(hex_code))
            self.btn_color_sample.setIcon(QIcon(pix))

            # If effect is currently Spento, switch back to Statico and restore brightness
            if self.combo_kb_effect.currentIndex() == 4:
                self.combo_kb_effect.setCurrentIndex(0)
                if self.slider_kb_bri.value() == 0:
                    restored = getattr(self, "_last_active_bri", 100) or 100
                    self.slider_kb_bri.setValue(restored)
                    self.lbl_kb_bri_val.setText(f"{restored}%")
        except Exception as e:
            logger.error("Error setting kb color: %s", e)

    def _pick_kb_color(self):
        try:
            initial = QColor(self.input_kb_hex.text())
            col = QColorDialog.getColor(initial, self, "Scegli Colore LED")
            if col.isValid():
                self._set_kb_color(col.name().upper())
        except Exception as e:
            logger.error("Error picking kb color: %s", e)

    def _on_kb_hex_edited(self, text: str):
        try:
            if len(text) in (4, 7) and text.startswith("#"):
                self._set_kb_color(text)
        except Exception as e:
            logger.error("Error on kb hex edited: %s", e)

    def _on_kb_bri_changed(self, val: int):
        try:
            self.lbl_kb_bri_val.setText(f"{val}%")
            if val > 0:
                self._last_active_bri = val
        except Exception as e:
            logger.error("Error on kb bri changed: %s", e)

    def _on_kb_effect_changed(self, idx: int):
        try:
            # 0: Statico, 1: Respiro, 2: Ciclo Colori, 3: Onda, 4: Spento
            has_color = idx in (0, 1)
            has_bri = idx != 4
            has_speed = idx in (1, 2, 3)
            has_dir = idx == 3

            # Dynamically show/hide rows based on active effect
            self.kb_form.setRowVisible(self.widget_color, has_color)
            self.kb_form.setRowVisible(self.widget_presets, has_color)
            self.kb_form.setRowVisible(self.widget_bri, has_bri)
            self.kb_form.setRowVisible(self.spin_kb_speed, has_speed)
            self.kb_form.setRowVisible(self.combo_kb_dir, has_dir)

            # If switching from "Spento" (4) to an active effect, restore brightness if it was 0
            if idx != 4 and self.slider_kb_bri.value() == 0:
                restored = getattr(self, "_last_active_bri", 100) or 100
                self.slider_kb_bri.setValue(restored)
                self.lbl_kb_bri_val.setText(f"{restored}%")
        except Exception as e:
            logger.error("Error on kb effect changed: %s", e)

    def _get_kb_effect_key(self) -> str:
        try:
            idx = self.combo_kb_effect.currentIndex()
            mapping = {0: "static", 1: "breathe", 2: "cycle", 3: "wave", 4: "off"}
            return mapping.get(idx, "static")
        except Exception:
            return "static"

    def _apply_kb_lighting(self):
        try:
            kb = self.manager.get_device("logitech_g515")
            if not kb:
                self.status_bar.showMessage("❌ Tastiera Logitech G515 non trovata.")
                return

            eff = self._get_kb_effect_key()
            color = self.input_kb_hex.text().strip()
            if not color.startswith("#"):
                color = "#" + color

            bri = self.slider_kb_bri.value()
            if bri == 0 and eff != "off":
                bri = getattr(self, "_last_active_bri", 100) or 100
                self.slider_kb_bri.setValue(bri)
                self.lbl_kb_bri_val.setText(f"{bri}%")

            speed = self.spin_kb_speed.value()
            direction = self.combo_kb_dir.currentText()

            ok = kb.apply_effect(eff, color_hex=color, brightness=bri, speed=speed, direction=direction)
            if ok:
                if bri > 0:
                    self._last_active_bri = bri
                # Save as active state
                self.config.setdefault("g515", {})["effect"] = eff
                self.config["g515"]["color"] = color
                self.config["g515"]["brightness"] = bri
                self.config["g515"]["speed"] = speed
                self.config["g515"]["direction"] = direction
                save_config(self.config)
                self.status_bar.showMessage("Configurazione inviata e memorizzata per il prossimo avvio ✓")
            else:
                self.status_bar.showMessage("⚠️ Tastiera non ha risposto. Riprova tra un istante.")
        except Exception as e:
            logger.error("Errore durante apply_kb_lighting: %s", e)
            self.status_bar.showMessage("⚠️ Errore durante l'invio alla tastiera.")

    def _turn_off_kb_lighting(self):
        try:
            kb = self.manager.get_device("logitech_g515")
            if kb:
                kb.apply_effect("off")

            cur_bri = self.slider_kb_bri.value()
            if cur_bri > 0:
                self._last_active_bri = cur_bri

            self.slider_kb_bri.blockSignals(True)
            self.slider_kb_bri.setValue(0)
            self.slider_kb_bri.blockSignals(False)
            self.lbl_kb_bri_val.setText("0%")

            self.combo_kb_effect.blockSignals(True)
            self.combo_kb_effect.setCurrentIndex(4)  # Spento
            self.combo_kb_effect.blockSignals(False)
            self._on_kb_effect_changed(4)

            self.config.setdefault("g515", {})["effect"] = "off"
            self.config["g515"]["brightness"] = 0
            save_config(self.config)
            self.status_bar.showMessage("LED tastiera spenti ✓")
        except Exception as e:
            logger.error("Errore durante lo spegnimento LED: %s", e)
            self.status_bar.showMessage(f"Avviso: {e}")

    def _save_kb_defaults(self):
        try:
            self.config.setdefault("g515", {})["effect"] = self._get_kb_effect_key()
            self.config["g515"]["color"] = self.input_kb_hex.text()
            self.config["g515"]["brightness"] = self.slider_kb_bri.value()
            self.config["g515"]["speed"] = self.spin_kb_speed.value()
            self.config["g515"]["direction"] = self.combo_kb_dir.currentText()
            if save_config(self.config):
                self.status_bar.showMessage("Configurazione tastiera salvata come predefinita ✓")
        except Exception as e:
            logger.error("Errore save_kb_defaults: %s", e)
            self.status_bar.showMessage("⚠️ Errore nel salvataggio della configurazione.")

    # --- Mouse Handlers ---

    def _set_mouse_dpi(self, dpi: int):
        try:
            self.slider_dpi.blockSignals(True)
            self.spin_dpi.blockSignals(True)
            self.slider_dpi.setValue(min(dpi, 16000))
            self.spin_dpi.setValue(dpi)
            self.slider_dpi.blockSignals(False)
            self.spin_dpi.blockSignals(False)
        except Exception as e:
            logger.error("Error setting mouse DPI UI: %s", e)

    def _on_mouse_slider_dpi_changed(self, val: int):
        try:
            self.spin_dpi.blockSignals(True)
            self.spin_dpi.setValue(val)
            self.spin_dpi.blockSignals(False)
        except Exception as e:
            logger.error("Error on mouse slider dpi changed: %s", e)

    def _on_mouse_spin_dpi_changed(self, val: int):
        try:
            self.slider_dpi.blockSignals(True)
            self.slider_dpi.setValue(min(val, 16000))
            self.slider_dpi.blockSignals(False)
        except Exception as e:
            logger.error("Error on mouse spin dpi changed: %s", e)

    def _apply_mouse_settings(self):
        try:
            mouse = self.manager.get_device("razer_deathadder")
            if not mouse:
                self.status_bar.showMessage("Mouse non trovato.")
                return

            dpi = self.spin_dpi.value()
            poll_str = self.combo_poll.currentText().replace(" Hz", "")
            poll_rate = int(poll_str) if poll_str.isdigit() else 1000

            ok_dpi = mouse.set_dpi(dpi)
            ok_poll = mouse.set_poll_rate(poll_rate)

            if ok_dpi or ok_poll:
                self.config.setdefault("deathadder", {})["dpi"] = dpi
                self.config.setdefault("deathadder", {})["poll_rate"] = poll_rate
                save_config(self.config)
                self.status_bar.showMessage(f"Mouse: DPI={dpi}, Polling={poll_rate}Hz applicati ✓")
            else:
                self.status_bar.showMessage("Impossibile applicare le impostazioni al mouse.")
        except Exception as e:
            logger.exception("Error applying mouse settings: %s", e)
            self.status_bar.showMessage(f"Errore mouse: {e}")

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
        self.config.setdefault("general", {})["poll_interval_sec"] = val
        save_config(self.config)
        self.poll_timer.setInterval(val * 1000)

    def _on_autostart_toggled(self, checked: bool):
        set_autostart_enabled(checked)
        self.config.setdefault("general", {})["autostart"] = checked
        save_config(self.config)
        self.status_bar.showMessage("Autostart abilitato ✓" if checked else "Autostart disabilitato.")

    def _trigger_udev_install(self):
        reply = QMessageBox.question(
            self,
            "Regole udev",
            "Verrà richiesta l'autenticazione per installare le regole udev in /etc/udev/rules.d/.\nProcedere?",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
        )
        if reply == QMessageBox.StandardButton.Yes:
            script = os.path.join(os.path.dirname(os.path.dirname(__file__)), "install-udev.sh")
            cmd = ["pkexec", "bash", script] if os.path.exists(script) else ["pkexec", "gear-ctl", "permissions", "--install"]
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

    # Ensure autostart entry is installed if enabled in configuration
    cfg = load_config()
    if cfg.get("general", {}).get("autostart", True) and not is_autostart_enabled():
        set_autostart_enabled(True)

    win = GearMainWindow()

    # If --tray or --minimized or -m in arguments (e.g. from autostart), stay in tray
    start_in_tray = any(arg in sys.argv for arg in ("--tray", "--minimized", "-m", "--autostart"))
    if not start_in_tray:
        win.show()

    sys.exit(app.exec())


if __name__ == "__main__":
    main()
