package id.tinydroid.lokasi;

import android.app.Activity;
import android.content.pm.PackageManager;
import android.location.Location;
import android.location.LocationManager;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Log;

public final class Main extends Activity {
    static final String T = "LocTest";
    LocationManager lm;
    Handler h;
    int got;
    void log(String s) { Log.i(T, s); }

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        lm = (LocationManager) getSystemService(LOCATION_SERVICE);
        if (checkSelfPermission("android.permission.ACCESS_FINE_LOCATION") != PackageManager.PERMISSION_GRANTED
                && checkSelfPermission("android.permission.ACCESS_COARSE_LOCATION") != PackageManager.PERMISSION_GRANTED) {
            log("asking for permission");
            requestPermissions(new String[] { "android.permission.ACCESS_FINE_LOCATION", "android.permission.ACCESS_COARSE_LOCATION" }, 3);
            return;
        }
        start();
    }
    @Override public void onRequestPermissionsResult(int c, String[] p, int[] r) {
        log("permission result " + (r.length > 0 ? r[0] : -99));
        if (r.length > 0 && r[0] == PackageManager.PERMISSION_GRANTED) start(); else log("DONE denied");
    }
    void start() {
        HandlerThread t = new HandlerThread("loctest"); t.start(); h = new Handler(t.getLooper());
        String P = checkSelfPermission("android.permission.ACCESS_FINE_LOCATION") == PackageManager.PERMISSION_GRANTED ? LocationManager.GPS_PROVIDER : LocationManager.NETWORK_PROVIDER;
        try {
            log("enabled " + lm.isLocationEnabled() + " providers " + lm.getAllProviders());
            for (String p : lm.getAllProviders()) log("provider " + p + " enabled " + lm.isProviderEnabled(p));
            Location last = lm.getLastKnownLocation(P);
            log("last " + (last == null ? "null" : last.getLatitude() + "," + last.getLongitude() + " acc " + last.getAccuracy()));
            lm.getCurrentLocation(P, null, r -> h.post(r), loc -> log("current " + (loc == null ? "null" : loc.getLatitude() + "," + loc.getLongitude())));
            lm.requestLocationUpdates(P, 1000, 0f, new android.location.LocationListener() {
                @Override public void onLocationChanged(Location l) {
                    if (++got <= 4) log("fix " + l.getProvider() + " " + l.getLatitude() + "," + l.getLongitude() + " alt " + (l.hasAltitude() ? l.getAltitude() : "none") + " acc " + l.getAccuracy() + " time " + l.getTime());
                    if (got == 3) { lm.removeUpdates(this); log("DONE fixes"); }
                }
                @Override public void onStatusChanged(String p, int s, android.os.Bundle e) { }
                @Override public void onProviderEnabled(String p) { }
                @Override public void onProviderDisabled(String p) { }
            }, h.getLooper());
        } catch (Throwable e) { log("FAIL " + Log.getStackTraceString(e)); }
    }
}
