package io.github.niiihuel.surco;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.util.Log;
import android.widget.Toast;

import com.google.android.gms.common.moduleinstall.ModuleInstall;
import com.google.android.gms.common.moduleinstall.ModuleInstallClient;
import com.google.android.gms.common.moduleinstall.ModuleInstallRequest;
import com.google.android.gms.common.moduleinstall.ModuleInstallStatusUpdate;
import com.google.mlkit.vision.barcode.common.Barcode;
import com.google.mlkit.vision.codescanner.GmsBarcodeScanner;
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions;
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning;

/**
 * QR scanner called from Rust over JNI (any thread). Opens Google's Code Scanner UI, which needs no
 * camera permission. A surco:// code is handed back to GpuiActivity as a deep link, the same path
 * the desktop handoff and Together invites take.
 *
 * The scanner's UI is a Play services module downloaded on demand: the manifest asks for it ahead
 * of time only for installs from the Play Store, and Surco's APK comes from its releases, so the
 * first scan installs the module and opens the scanner once it is in.
 */
public final class SurcoScanner {

    private static final String TAG = "SurcoScanner";
    private static final String SCHEME = "surco://";

    private SurcoScanner() {}

    public static void scan(Activity activity) {
        if (activity == null) {
            Log.w(TAG, "scan called without an activity");
            return;
        }
        activity.runOnUiThread(() -> {
            GmsBarcodeScannerOptions options = new GmsBarcodeScannerOptions.Builder()
                .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
                .enableAutoZoom()
                .build();
            GmsBarcodeScanner scanner = GmsBarcodeScanning.getClient(activity, options);
            ModuleInstallClient modules = ModuleInstall.getClient(activity);
            modules.areModulesAvailable(scanner)
                .addOnSuccessListener(available -> {
                    if (available.areModulesAvailable()) {
                        start(activity, scanner);
                    } else {
                        install(activity, modules, scanner);
                    }
                })
                .addOnFailureListener(e -> failed(activity, e));
        });
    }

    /** Downloads the scanner's UI module, then opens the scanner. */
    private static void install(Activity activity, ModuleInstallClient modules, GmsBarcodeScanner scanner) {
        Toast.makeText(activity, "Preparando el escáner…", Toast.LENGTH_SHORT).show();
        ModuleInstallRequest request = ModuleInstallRequest.newBuilder()
            .addApi(scanner)
            .setListener(update -> {
                int state = update.getInstallState();
                if (state == ModuleInstallStatusUpdate.InstallState.STATE_COMPLETED) {
                    start(activity, scanner);
                } else if (state == ModuleInstallStatusUpdate.InstallState.STATE_FAILED
                        || state == ModuleInstallStatusUpdate.InstallState.STATE_CANCELED) {
                    failed(activity, new IllegalStateException("module install state " + state));
                }
            })
            .build();
        modules.installModules(request)
            .addOnSuccessListener(response -> {
                // Already in: no progress updates follow, so the scanner opens now.
                if (response.areModulesAlreadyInstalled()) {
                    start(activity, scanner);
                }
            })
            .addOnFailureListener(e -> failed(activity, e));
    }

    private static void start(Activity activity, GmsBarcodeScanner scanner) {
        scanner.startScan()
            .addOnSuccessListener(barcode -> {
                String raw = barcode.getRawValue();
                if (raw == null || !raw.startsWith(SCHEME)) {
                    Toast.makeText(activity, "Ese código no es de Surco", Toast.LENGTH_SHORT).show();
                    return;
                }
                Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(raw))
                    .setPackage(activity.getPackageName())
                    .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP);
                activity.startActivity(intent);
            })
            .addOnCanceledListener(() -> Log.w(TAG, "scan canceled"))
            .addOnFailureListener(e -> failed(activity, e));
    }

    private static void failed(Activity activity, Exception e) {
        Log.w(TAG, "scan failed", e);
        Toast.makeText(activity, "No se pudo abrir el escáner", Toast.LENGTH_SHORT).show();
    }
}
