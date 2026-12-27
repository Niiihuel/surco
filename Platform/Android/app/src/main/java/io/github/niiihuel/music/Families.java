package io.github.niiihuel.music;

import java.net.Inet4Address;
import java.net.Inet6Address;
import java.net.InetAddress;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.concurrent.TimeUnit;

import okhttp3.Call;
import okhttp3.Dns;
import okhttp3.OkHttpClient;
import okhttp3.Request;

/**
 * What youtube/family.rs does in the engine, for the player of the phone: YouTube ties the address of a file to the IP
 * that asked for it, so the file is asked for by the same family, IPv4 or IPv6.
 */
final class Families implements Call.Factory {
    private final OkHttpClient any, four, six;

    Families(Dns dns) {
        any = new OkHttpClient.Builder().dns(dns).connectTimeout(8, TimeUnit.SECONDS).build();
        four = only(Inet4Address.class, dns);
        six = only(Inet6Address.class, dns);
    }

    /** The other family comes last, for when this one cannot connect, and soon enough to have its turn. */
    private OkHttpClient only(Class<? extends InetAddress> own, Dns dns) {
        return any.newBuilder().connectTimeout(3, TimeUnit.SECONDS).dns(host -> {
            List<InetAddress> known = new ArrayList<>(dns.lookup(host));
            known.sort(Comparator.comparing(ip -> !own.isInstance(ip)));
            return known;
        }).build();
    }

    @Override
    public Call newCall(Request request) {
        String ip = request.url().host().endsWith(".googlevideo.com") ? request.url().queryParameter("ip") : null;
        OkHttpClient http = ip == null ? any : ip.contains(":") ? six : ip.contains(".") ? four : any;
        return http.newCall(request);
    }
}
