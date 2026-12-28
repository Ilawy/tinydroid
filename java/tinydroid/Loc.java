package tinydroid;

import android.app.PendingIntent;
import android.location.*;
import android.os.Bundle;
import android.os.ICancellationSignal;
import android.os.RemoteException;
import android.os.SystemClock;
import com.android.internal.location.ProviderProperties;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * The location service: one virtual location whose fixes come from fixed coordinates, a GPX track,
 * or a GPS receiver of the computer (see core/src/fw/loc). Present only with --location, so that
 * without one apps see no location providers and location permission is refused.
 */
public final class Loc extends ILocationManager.Stub {
    static native int[] info();
    static native void bind(Object loc);
    static native void want(long ms);
    /** {lat, lon, alt, hasAlt, accuracy, speed, bearing, wallMs} as long bits, or null. */
    static native long[] now();
    static native void close();

    private static Loc only;
    static Loc get() { if (!available()) return null; if (only == null) only = new Loc(); return only; }
    static boolean available() { return info()[0] != 0; }

    private static final String[] PROVIDERS = { LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER, LocationManager.FUSED_PROVIDER };
    private static final List<String> ALL = Arrays.asList(PROVIDERS);
    private static final ArrayList<String> testProviders = new ArrayList<>();
    private final ArrayList<Sub> subs = new ArrayList<>();
    private final ArrayList<Location> last = new ArrayList<>();

    private static final class Sub {
        final ILocationListener listener;
        final PendingIntent pi;
        final String pkg, provider;
        final boolean fine;
        final long interval;
        Sub(ILocationListener l, PendingIntent p, String pkg, String provider, boolean fine, long interval) {
            this.listener = l; this.pi = p; this.pkg = pkg; this.provider = provider; this.fine = fine; this.interval = interval;
        }
    }

    Loc() { bind(this); }

    private static boolean fine(String pkg) { return "android".equals(pkg) || Pm.get().perm("android.permission.ACCESS_FINE_LOCATION", pkg) == 0; }
    private static boolean coarse(String pkg) { return fine(pkg) || Pm.get().perm("android.permission.ACCESS_COARSE_LOCATION", pkg) == 0; }
    private static void need(String pkg, boolean high) {
        if (!(high ? fine(pkg) : coarse(pkg))) throw new SecurityException(high ? "Fine location permission is not granted" : "Location permission is not granted");
    }

    /** Called by core/src/fw/loc on the main looper. */
    public void fix(double lat, double lon, double alt, float acc, float speed, float bearing, long elapsedNs) {
        if (!available()) return;
        long[] n = now();
        if (n == null) return;
        long wall = n[7];
        ArrayList<Sub> copy;
        synchronized (subs) { copy = new ArrayList<>(subs); }
        for (String provider : PROVIDERS) {
            Location l = make(provider, lat, lon, alt, acc, speed, bearing, wall, elapsedNs, true);
            last.removeIf(x -> provider.equals(x.getProvider()));
            last.add(l);
            for (Sub s : copy) {
                if (!provider.equals(s.provider)) continue;
                Location out = s.fine ? l : make(provider, lat, lon, alt, acc, speed, bearing, wall, elapsedNs, false);
                if (s.listener == null) continue;
                try { s.listener.onLocationChanged(out); } catch (RemoteException e) {
                    synchronized (subs) { subs.remove(s); }
                }
            }
        }
    }

    private static Location make(String provider, double lat, double lon, double alt, float acc, float speed, float bearing, long wall, long elapsedNs, boolean exact) {
        Location l = new Location(provider);
        double la = exact ? lat : Math.round(lat * 500) / 500.0;
        double lo = exact ? lon : Math.round(lon * 500) / 500.0;
        l.setLatitude(la);
        l.setLongitude(lo);
        l.setTime(wall > 0 ? wall : System.currentTimeMillis());
        l.setElapsedRealtimeNanos(elapsedNs > 0 ? elapsedNs : SystemClock.elapsedRealtimeNanos());
        l.setAccuracy(exact ? Math.max(1.0f, acc) : Math.max(2000.0f, acc));
        if (provider.equals(LocationManager.GPS_PROVIDER)) {
            if (alt != 0.0) l.setAltitude(alt);
            if (speed > 0) l.setSpeed(speed);
            if (bearing != 0) l.setBearing(bearing);
        }
        return l;
    }

    private static Location current(LocationRequest request, String pkg) {
        long[] n = now();
        if (n == null) return null;
        boolean high = request != null && request.getQuality() == 100;
        need(pkg, high);
        String provider = request == null || request.getProvider() == null ? LocationManager.FUSED_PROVIDER : request.getProvider();
        if (!ALL.contains(provider)) provider = LocationManager.FUSED_PROVIDER;
        return make(provider, Double.longBitsToDouble(n[0]), Double.longBitsToDouble(n[1]), Double.longBitsToDouble(n[2]),
                Float.intBitsToFloat((int) n[4]), Float.intBitsToFloat((int) n[5]), Float.intBitsToFloat((int) n[6]), n[7], SystemClock.elapsedRealtimeNanos(), fine(pkg));
    }

    @Override public List<String> getAllProviders() { return available() ? ALL : new ArrayList<>(); }
    @Override public List<String> getProviders(Criteria criteria, boolean enabledOnly) {
        if (!available()) return new ArrayList<>();
        ArrayList<String> l = new ArrayList<>(ALL);
        if (criteria != null && criteria.getAccuracy() == Criteria.ACCURACY_COARSE) l.remove(LocationManager.GPS_PROVIDER);
        return l;
    }
    @Override public String getBestProvider(Criteria c, boolean enabledOnly) {
        return !available() ? null : c != null && c.getAccuracy() == Criteria.ACCURACY_COARSE ? LocationManager.NETWORK_PROVIDER : LocationManager.GPS_PROVIDER;
    }
    @Override public ProviderProperties getProviderProperties(String provider) {
        if (LocationManager.GPS_PROVIDER.equals(provider)) return new ProviderProperties(false, true, false, false, true, true, true, Criteria.POWER_HIGH, Criteria.ACCURACY_FINE);
        if (LocationManager.NETWORK_PROVIDER.equals(provider)) return new ProviderProperties(true, false, false, false, false, false, false, Criteria.POWER_LOW, Criteria.ACCURACY_COARSE);
        if (LocationManager.FUSED_PROVIDER.equals(provider)) return new ProviderProperties(true, false, false, false, true, true, true, Criteria.POWER_MEDIUM, Criteria.ACCURACY_FINE);
        return null;
    }
    @Override public boolean isProviderPackage(String pkg) { return false; }
    @Override public List<String> getProviderPackages(String provider) { return new ArrayList<>(); }
    @Override public boolean isProviderEnabledForUser(String provider, int user) { return available() && (ALL.contains(provider) || testProviders.contains(provider)); }
    @Override public boolean isLocationEnabledForUser(int user) { return available() || !testProviders.isEmpty(); }
    @Override public void setLocationEnabledForUser(boolean enabled, int user) { }

    @Override public Location getLastLocation(LocationRequest request, String pkg, String feature) { return available() ? current(request, pkg) : null; }
    @Override public boolean getCurrentLocation(LocationRequest request, ICancellationSignal cancel, ILocationListener listener, String pkg, String feature, String listenerId) {
        if (!available() || listener == null) return false;
        Location l = current(request, pkg);
        if (l == null) return false;
        try { listener.onLocationChanged(l); } catch (RemoteException e) { return false; }
        return true;
    }
    @Override public void requestLocationUpdates(LocationRequest request, ILocationListener listener, PendingIntent intent, String pkg, String feature, String listenerId) {
        if (!available()) return;
        boolean high = request != null && request.getQuality() == 100;
        need(pkg, high);
        if (listener == null && intent == null) return;
        long interval = 1000;
        if (request != null) {
            long min = request.getFastestInterval();
            long want = request.getInterval();
            interval = min > 0 ? min : want > 0 ? want : 1000;
        }
        interval = Math.max(100, Math.min(60_000, interval));
        String provider = request == null || request.getProvider() == null ? (fine(pkg) ? LocationManager.GPS_PROVIDER : LocationManager.NETWORK_PROVIDER) : request.getProvider();
        if (!ALL.contains(provider)) provider = LocationManager.GPS_PROVIDER;
        synchronized (subs) {
            subs.removeIf(s -> listener != null ? s.listener == listener : s.pi == intent);
            subs.add(new Sub(listener, intent, pkg, provider, fine(pkg), interval));
            long min = interval;
            for (Sub s : subs) min = Math.min(min, s.interval);
            want(min);
        }
    }
    @Override public void removeUpdates(ILocationListener listener, PendingIntent intent) {
        synchronized (subs) {
            subs.removeIf(s -> listener != null ? s.listener == listener : s.pi == intent);
            long min = 1000;
            for (Sub s : subs) min = Math.min(min, s.interval);
            want(min);
        }
    }
    @Override public void locationCallbackFinished(ILocationListener listener) { }

    @Override public boolean geocoderIsPresent() { return false; }
    @Override public String getFromLocation(double lat, double lon, int max, GeocoderParams p, List<Address> addrs) { return ""; }
    @Override public String getFromLocationName(String name, double a, double b, double c, double d, int max, GeocoderParams p, List<Address> addrs) { return ""; }
    @Override public boolean registerGnssStatusCallback(IGnssStatusListener cb, String pkg, String feature) { return false; }
    @Override public void unregisterGnssStatusCallback(IGnssStatusListener cb) { }
    @Override public boolean addGnssMeasurementsListener(GnssRequest r, IGnssMeasurementsListener cb, String pkg, String feature) { return false; }
    @Override public void removeGnssMeasurementsListener(IGnssMeasurementsListener cb) { }
    @Override public boolean addGnssAntennaInfoListener(IGnssAntennaInfoListener cb, String pkg, String feature) { return false; }
    @Override public void removeGnssAntennaInfoListener(IGnssAntennaInfoListener cb) { }
    @Override public boolean addGnssNavigationMessageListener(IGnssNavigationMessageListener cb, String pkg, String feature) { return false; }
    @Override public void removeGnssNavigationMessageListener(IGnssNavigationMessageListener cb) { }
    @Override public boolean addGnssBatchingCallback(IBatchedLocationCallback cb, String pkg, String feature) { return false; }
    @Override public void removeGnssBatchingCallback() { }
    @Override public boolean startGnssBatch(long period, boolean wake, String pkg, String feature) { return false; }
    @Override public void flushGnssBatch(String pkg) { }
    @Override public boolean stopGnssBatch() { return false; }
    @Override public long getGnssCapabilities() { return 0; }
    @Override public int getGnssYearOfHardware() { return 0; }
    @Override public String getGnssHardwareModelName() { return "Tinydroid"; }
    @Override public int getGnssBatchSize(String pkg) { return 0; }
    @Override public LocationTime getGnssTimeMillis() { return null; }
    @Override public void injectGnssMeasurementCorrections(GnssMeasurementCorrections c, String pkg) { }
    @Override public void injectLocation(Location l) { }
    @Override public void requestGeofence(LocationRequest r, Geofence g, PendingIntent i, String pkg, String feature) { }
    @Override public void removeGeofence(Geofence g, PendingIntent i, String pkg) { }
    @Override public boolean sendExtraCommand(String provider, String command, Bundle extras) { return false; }
    @Override public void setExtraLocationControllerPackage(String pkg) { }
    @Override public String getExtraLocationControllerPackage() { return null; }
    @Override public void setExtraLocationControllerPackageEnabled(boolean on) { }
    @Override public boolean isExtraLocationControllerPackageEnabled() { return false; }
    @Override public String[] getBackgroundThrottlingWhitelist() { return new String[0]; }
    @Override public String[] getIgnoreSettingsWhitelist() { return new String[0]; }
    @Override public void addTestProvider(String name, ProviderProperties p, String pkg, String feature) { synchronized (testProviders) { if (!testProviders.contains(name)) testProviders.add(name); } }
    @Override public void removeTestProvider(String name, String pkg, String feature) { synchronized (testProviders) { testProviders.remove(name); } }
    @Override public void setTestProviderLocation(String name, Location l, String pkg, String feature) { }
    @Override public void setTestProviderEnabled(String name, boolean on, String pkg, String feature) { }
    @Override public List<LocationRequest> getTestProviderCurrentRequests(String provider) { return new ArrayList<>(); }
}
