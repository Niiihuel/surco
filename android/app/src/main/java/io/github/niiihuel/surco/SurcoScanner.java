package io.github.niiihuel.surco;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.util.Log;
import android.widget.Toast;

import com.google.mlkit.vision.barcode.common.Barcode;
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions;
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning;

/**
 * QR scanner called from Rust over JNI (any thread). Opens Google's Code Scanner UI, which needs no
 * camera permission. A surco:// code is handed back to GpuiActivity as a deep link, the same path
 * the desktop handoff and Together invites take.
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
            GmsBarcodeScanning.getClient(activity, options).startScan()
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
                .addOnFailureListener(e -> {
                    Log.w(TAG, "scan failed", e);
                    Toast.makeText(activity, "No se pudo abrir el escáner", Toast.LENGTH_SHORT).show();
                });
        });
    }
}
