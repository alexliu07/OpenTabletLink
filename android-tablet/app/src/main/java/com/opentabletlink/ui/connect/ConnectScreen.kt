package com.opentabletlink.ui.connect

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Draw
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material.icons.rounded.RadioButtonUnchecked
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.Usb
import androidx.compose.material.icons.rounded.Wifi
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LargeTopAppBar
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.opentabletlink.data.PairQrPayload
import com.opentabletlink.i18n.LocalStrings
import com.opentabletlink.net.ConnectionState
import com.opentabletlink.pairing.QrScannerDialog
import com.opentabletlink.ui.AppScreen
import com.opentabletlink.ui.TabletViewModel
import com.opentabletlink.usb.UsbAdbMonitor

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ConnectScreen(viewModel: TabletViewModel) {
    val context = LocalContext.current
    val str = LocalStrings.current
    val connState by viewModel.grpcClient.connectionState.collectAsState()
    val discovered by viewModel.mdns.servers.collectAsState()
    val paired by viewModel.pairedServers.collectAsState()
    val usbStatus by viewModel.usbMonitor.status.collectAsState()
    val statusMsg by viewModel.statusMessage.collectAsState()

    var selectedTab by remember { mutableIntStateOf(0) } // 0 = Wi-Fi, 1 = USB
    var showQrScanner by remember { mutableStateOf(false) }
    var showManualDialog by remember { mutableStateOf(false) }

    if (showQrScanner) {
        QrScannerDialog(
            onScanned = { payload ->
                showQrScanner = false
                viewModel.pairAndConnect(payload)
            },
            onDismiss = { showQrScanner = false }
        )
    }

    if (showManualDialog) {
        ManualPairDialog(
            onSubmit = { payload ->
                showManualDialog = false
                viewModel.pairAndConnect(payload)
            },
            onDismiss = { showManualDialog = false }
        )
    }

    Scaffold(
        topBar = {
            LargeTopAppBar(
                windowInsets = WindowInsets.safeDrawing.only(
                    WindowInsetsSides.Top + WindowInsetsSides.Horizontal
                ),
                title = {
                    Text("OpenTabletLink", style = MaterialTheme.typography.headlineMedium)
                },
                actions = {
                    if (connState is ConnectionState.Connected) {
                        FilledTonalButton(onClick = { viewModel.navigateTo(AppScreen.TABLET) }) {
                            Icon(Icons.Rounded.Draw, contentDescription = null)
                            Spacer(Modifier.width(6.dp))
                            Text(str.canvas)
                        }
                    }
                    IconButton(onClick = { viewModel.navigateTo(AppScreen.SETTINGS) }) {
                        Icon(Icons.Rounded.Settings, contentDescription = str.settings)
                    }
                }
            )
        },
        floatingActionButton = {
            if (selectedTab == 0) {
                ExtendedFloatingActionButton(
                    onClick = { showQrScanner = true },
                    icon = { Icon(Icons.Rounded.QrCodeScanner, contentDescription = null) },
                    text = { Text(str.scanPcQr) },
                    containerColor = MaterialTheme.colorScheme.primaryContainer,
                    contentColor = MaterialTheme.colorScheme.onPrimaryContainer
                )
            }
        }
    ) { padding ->
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
            contentPadding = PaddingValues(horizontal = 20.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp)
        ) {
            item {
                SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                    SegmentedButton(
                        selected = selectedTab == 0,
                        onClick = { selectedTab = 0 },
                        shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2),
                        icon = { Icon(Icons.Rounded.Wifi, contentDescription = null) }
                    ) {
                        Text(str.wifiLan)
                    }
                    SegmentedButton(
                        selected = selectedTab == 1,
                        onClick = { selectedTab = 1 },
                        shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                        icon = { Icon(Icons.Rounded.Usb, contentDescription = null) }
                    ) {
                        Text(str.usbCableLowestLatency)
                    }
                }
            }

            if (statusMsg != null || connState is ConnectionState.Error) {
                item {
                    val text = statusMsg ?: (connState as? ConnectionState.Error)?.message ?: ""
                    Surface(
                        color = MaterialTheme.colorScheme.errorContainer,
                        shape = MaterialTheme.shapes.medium,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Row(
                            modifier = Modifier.padding(14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween
                        ) {
                            Text(
                                text = text,
                                color = MaterialTheme.colorScheme.onErrorContainer,
                                style = MaterialTheme.typography.bodyMedium,
                                modifier = Modifier.weight(1f)
                            )
                            TextButton(onClick = { viewModel.clearStatusMessage() }) {
                                Text(str.dismiss)
                            }
                        }
                    }
                }
            }

            if (selectedTab == 0) {
                item {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(str.pairedPcs, style = MaterialTheme.typography.titleMedium)
                        TextButton(onClick = { showManualDialog = true }) {
                            Text(str.manualIpCode)
                        }
                    }
                }

                if (paired.isEmpty()) {
                    item {
                        Card(
                            colors = CardDefaults.cardColors(
                                containerColor = MaterialTheme.colorScheme.surfaceVariant
                            ),
                            shape = MaterialTheme.shapes.large,
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Column(
                                modifier = Modifier.padding(20.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp)
                            ) {
                                Text(str.noPcPairedYet, style = MaterialTheme.typography.titleMedium)
                                Text(
                                    str.noPcPairedDesc,
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                            }
                        }
                    }
                } else {
                    items(paired, key = { it.serverId }) { srv ->
                        val lanMatch = discovered.firstOrNull { it.serverId == srv.serverId }
                        ElevatedCard(
                            shape = MaterialTheme.shapes.large,
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(16.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(14.dp)
                            ) {
                                Icon(
                                    Icons.Rounded.Computer,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.primary,
                                    modifier = Modifier.size(32.dp)
                                )
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(srv.serverName, style = MaterialTheme.typography.titleMedium)
                                    val hostLabel = lanMatch?.host ?: srv.hosts.firstOrNull() ?: str.unknownIp
                                    Text(
                                        if (lanMatch != null) "${str.onlineViaMdns} · $hostLabel:${lanMatch.port}"
                                        else "${str.lastIp} · $hostLabel:${srv.port}",
                                        style = MaterialTheme.typography.bodyMedium,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant
                                    )
                                }
                                IconButton(onClick = { viewModel.removePairedServer(srv.serverId) }) {
                                    Icon(Icons.Rounded.DeleteOutline, contentDescription = null)
                                }
                                Button(onClick = { viewModel.connectWifi(srv, lanMatch?.host) }) {
                                    Text(str.connect)
                                }
                            }
                        }
                    }
                }

                if (discovered.isNotEmpty()) {
                    item {
                        Text(str.discoveredOnLan, style = MaterialTheme.typography.titleMedium)
                    }
                    items(discovered, key = { "${it.serverId}_${it.host}" }) { d ->
                        Card(
                            shape = MaterialTheme.shapes.medium,
                            colors = CardDefaults.cardColors(
                                containerColor = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.65f)
                            ),
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Row(
                                modifier = Modifier.padding(14.dp),
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(d.serviceName, style = MaterialTheme.typography.titleMedium)
                                    Text(
                                        "${d.host}:${d.port}",
                                        style = MaterialTheme.typography.bodyMedium,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant
                                    )
                                }
                                val alreadyPaired = paired.firstOrNull { it.serverId == d.serverId }
                                if (alreadyPaired != null) {
                                    FilledTonalButton(onClick = { viewModel.connectWifi(alreadyPaired, d.host) }) {
                                        Text(str.connect)
                                    }
                                } else {
                                    OutlinedButton(onClick = { showQrScanner = true }) {
                                        Text(str.pairViaQr)
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                item {
                    ElevatedCard(
                        shape = MaterialTheme.shapes.large,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Column(
                            modifier = Modifier.padding(20.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp)
                        ) {
                            Text(str.usbDirect, style = MaterialTheme.typography.titleLarge)
                            Text(
                                str.usbDirectDesc,
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                            ChecklistRow(str.usbStep1, usbStatus.usbCableConnected)
                            ChecklistRow(str.usbStep2, usbStatus.developerOptionsEnabled)
                            ChecklistRow(str.usbStep3, usbStatus.adbEnabled)

                            Spacer(Modifier.height(4.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                if (!usbStatus.adbEnabled) {
                                    OutlinedButton(onClick = { UsbAdbMonitor.openDeveloperSettings(context) }) {
                                        Text(str.openDeveloperSettings)
                                    }
                                }
                                Button(onClick = { viewModel.connectUsb() }) {
                                    Icon(Icons.Rounded.Usb, contentDescription = null)
                                    Spacer(Modifier.width(6.dp))
                                    Text(str.connectOverUsb)
                                }
                            }
                        }
                    }
                }
            }

            item {
                AnimatedVisibility(visible = true) {
                    Spacer(Modifier.height(72.dp))
                }
            }
        }
    }
}

@Composable
private fun ChecklistRow(label: String, done: Boolean) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        Icon(
            imageVector = if (done) Icons.Rounded.CheckCircle else Icons.Rounded.RadioButtonUnchecked,
            contentDescription = null,
            tint = if (done) MaterialTheme.colorScheme.secondary else MaterialTheme.colorScheme.outline
        )
        Text(label, style = MaterialTheme.typography.bodyMedium)
    }
}

@Composable
private fun ManualPairDialog(
    onSubmit: (PairQrPayload) -> Unit,
    onDismiss: () -> Unit
) {
    val str = LocalStrings.current
    var ip by remember { mutableStateOf("") }
    var port by remember { mutableStateOf("57111") }
    var shortCode by remember { mutableStateOf("") }
    var fingerprint by remember { mutableStateOf("") }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(str.manualPairingTitle) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(value = ip, onValueChange = { ip = it }, label = { Text(str.manualIpHint) }, singleLine = true)
                OutlinedTextField(value = port, onValueChange = { port = it }, label = { Text(str.manualPortHint) }, singleLine = true)
                OutlinedTextField(value = shortCode, onValueChange = { shortCode = it }, label = { Text(str.manualCodeHint) }, singleLine = true)
                OutlinedTextField(value = fingerprint, onValueChange = { fingerprint = it }, label = { Text(str.manualFpHint) }, singleLine = true)
            }
        },
        confirmButton = {
            Button(
                enabled = ip.isNotBlank() && shortCode.isNotBlank() && fingerprint.isNotBlank(),
                onClick = {
                    onSubmit(
                        PairQrPayload(
                            version = "OTL-PAIR-v1",
                            serverId = "manual-$ip",
                            serverName = "PC ($ip)",
                            hosts = listOf(ip.trim()),
                            port = port.toIntOrNull() ?: 57111,
                            certFingerprint = fingerprint.trim(),
                            token = shortCode.trim()
                        )
                    )
                }
            ) {
                Text(str.pair)
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text(str.cancel) }
        }
    )
}
