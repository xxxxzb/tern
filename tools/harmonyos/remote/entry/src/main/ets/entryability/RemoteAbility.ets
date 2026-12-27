import { AbilityConstant, Want } from '@kit.AbilityKit';
import { connection } from '@kit.NetworkKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { scanBarcode, scanCore } from '@kit.ScanKit';
import tern from 'libentry.so';
import EntryAbility from './EntryAbility';

export default class RemoteAbility extends EntryAbility {
  private scanning: boolean = false;
  private network?: connection.NetConnection;
  private route?: number;
  private validated: boolean = false;

  onCreate(want?: Want): void {
    super.onCreate();
    try {
      tern.setScanner(() => { this.scan(); });
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot register the QR scanner');
    }
    this.openDebugWant(want);
    this.watchNetwork();
  }

  onNewWant(want: Want, launch: AbilityConstant.LaunchParam): void {
    this.openDebugWant(want);
  }

  private openDebugWant(want?: Want): void {
    if (!this.scanning && this.context.applicationInfo.debug && want?.uri) {
      tern.openUrl(want.uri);
    }
  }

  private showScanError(message: Resource): void {
    try {
      this.main?.getUIContext().getPromptAction().showToast({ message });
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot show scan error');
    }
  }

  private async scan(): Promise<void> {
    const main = this.main;
    if (!main || this.scanning) {
      return;
    }
    this.scanning = true;
    try {
      const result = await scanBarcode.startScanForResult(this.context, {
        scanTypes: [scanCore.ScanType.QR_CODE], enableAlbum: true
      });
      if (main !== this.main) {
        return;
      }
      if (result.scanType !== scanCore.ScanType.QR_CODE || !tern.openUrl(result.originalValue)) {
        this.showScanError($r('app.string.invalid_code'));
      }
    } catch (error) {
      if (error.code === 1000500002 || main !== this.main) {
        return;
      }
      this.showScanError($r('app.string.scan_failed'));
    } finally {
      this.scanning = false;
    }
  }

  private watchNetwork(): void {
    try {
      const network = connection.createNetConnection();
      this.network = network;
      network.register((error) => {
        if (error) {
          hilog.warn(0, 'Tern', 'Network monitoring unavailable');
        }
        this.checkRoute();
      });
      network.on('netAvailable', () => this.checkRoute());
      network.on('netLost', (net) => {
        if (this.network && this.route === net.netId) {
          this.route = 0;
          this.validated = false;
          tern.networkChanged(false);
        }
        this.checkRoute();
      });
      network.on('netCapabilitiesChange', (info) => this.checkRoute(info));
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot monitor the default network');
    }
  }

  private checkRoute(info?: connection.NetCapabilityInfo): void {
    if (!this.network) {
      return;
    }
    try {
      const current = connection.getDefaultNetSync();
      const changed = this.route !== current.netId;
      if (changed) {
        this.route = current.netId;
        this.validated = false;
        tern.networkChanged(current.netId > 0);
      }
      if (current.netId <= 0) {
        return;
      }
      const caps = info && info.netHandle.netId === current.netId ?
        info.netCap.networkCap : connection.getNetCapabilitiesSync(current).networkCap;
      if (!caps || caps.includes(connection.NetCap.NET_CAPABILITY_CHECKING_CONNECTIVITY)) {
        return;
      }
      const validated = caps.includes(connection.NetCap.NET_CAPABILITY_VALIDATED);
      if (!changed && validated && !this.validated) {
        tern.networkChanged(true);
      }
      this.validated = validated;
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot determine the default network');
    }
  }

  onForeground(): void {
    this.checkRoute();
    super.onForeground();
  }

  onDestroy(): void {
    const network = this.network;
    this.network = undefined;
    this.main = undefined;
    super.onDestroy();
    try {
      network?.unregister(() => {});
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot unregister the network listener');
    }
  }
}
