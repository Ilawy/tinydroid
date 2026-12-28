#!/bin/bash
# lokasi.sh: the virtual location with fixed coordinates, a GPX track, coarse permission and none
# (tests/lokasi), through the real LocationManager.
cd "$(dirname "$0")/.."; BIN=${BIN:-target/${P:-quick}/tinydroid}; SYS=${SYS:-image}; O=${O:-target/lokasi}; mkdir -p $O; A=target/lokasi.apk
[ -f $A ] && [ -z "$(find tests/lokasi tests/apk.sh -newer $A -type f)" ] || bash tests/apk.sh tests/lokasi $A > $O/apk.log 2>&1 || { cat $O/apk.log; exit 1; }
cat > $O/track.gpx <<'GPX'
<?xml version="1.0"?>
<gpx version="1.1" creator="test"><trk><trkseg>
<trkpt lat="30.0000" lon="31.0000"><ele>10</ele><time>2020-01-01T00:00:00Z</time></trkpt>
<trkpt lat="30.0100" lon="31.0200"><ele>20</ele><time>2020-01-01T00:00:02Z</time></trkpt>
<trkpt lat="30.0200" lon="31.0400"><ele>30</ele><time>2020-01-01T00:00:04Z</time></trkpt>
</trkseg></trk></gpx>
GPX
bad=0
run() {
  local name=$1; shift; local D=target/lokasi.$name.data L=$O/$name.log
  rm -rf $D; mkdir -p $D/data/system/grants
  [ "$name" = none ] || echo "$1" > $D/data/system/grants/id.tinydroid.lokasi
  [ "$name" = none ] || shift
  timeout ${T:-40} $BIN $A --sys $SYS --data $D --no-adb --log 4 "$@" --script "wait 5000" > $L 2>&1 < /dev/null
  grep -aq "panicked" $L && { echo "$name: panic"; bad=1; }
}
run fixed "android.permission.ACCESS_FINE_LOCATION" --location 30.0444,31.2357,25
grep -aq "LocTest: enabled true providers \[gps, network, fused\]" $O/fixed.log && grep -aq "LocTest: last 30.0444,31.2357 acc 10.0" $O/fixed.log && grep -aq "LocTest: current 30.0444,31.2357" $O/fixed.log && grep -aq "LocTest: fix gps 30.0444,31.2357 alt 25.0" $O/fixed.log && grep -aq "LocTest: DONE fixes" $O/fixed.log && echo "fixed: providers, last, current and updates ok" || { echo "fixed: FAILED"; tail -20 $O/fixed.log; bad=1; }
run gpx "android.permission.ACCESS_FINE_LOCATION" --location gpx:$O/track.gpx
grep -aq "LocTest: fix gps 30.00" $O/gpx.log && [ "$(grep -ac 'LocTest: fix gps' $O/gpx.log)" -ge 2 ] && echo "gpx: track replay ok" || { echo "gpx: FAILED"; tail -20 $O/gpx.log; bad=1; }
run coarse android.permission.ACCESS_COARSE_LOCATION --location 30.0444,31.2357,25
grep -aq "LocTest: last 30.044,31.236 acc 2000.0" $O/coarse.log && grep -aq "LocTest: fix network 30.044,31.236" $O/coarse.log && echo "coarse: reduced accuracy ok" || { echo "coarse: FAILED"; tail -20 $O/coarse.log; bad=1; }
run none
grep -aq "LocTest: DONE denied" $O/none.log && ! grep -aq "virtual location is on" $O/none.log && echo "none: no location, permission refused ok" || { echo "none: FAILED"; tail -20 $O/none.log; bad=1; }
exit $bad
