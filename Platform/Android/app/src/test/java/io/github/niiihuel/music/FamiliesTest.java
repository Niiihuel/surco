package io.github.niiihuel.music;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

import java.io.IOException;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

import okhttp3.Request;
import okhttp3.Response;

public class FamiliesTest {
    private static void serve(ServerSocket server, String name) {
        Thread thread = new Thread(() -> {
            while (true) {
                try (Socket socket = server.accept()) {
                    socket.getInputStream().read(new byte[2048]);
                    socket.getOutputStream().write(("HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\n" + name).getBytes(StandardCharsets.UTF_8));
                } catch (IOException gone) {
                    return;
                }
            }
        });
        thread.setDaemon(true);
        thread.start();
    }

    private static String ask(String host, int port, String ip, String... known) throws IOException {
        List<InetAddress> addresses = new ArrayList<>();
        for (String one : known) addresses.add(InetAddress.getByName(one));
        Request request = new Request.Builder().url("http://" + host + ":" + port + "/a?ip=" + ip).build();
        try (Response answer = new Families(name -> addresses).newCall(request).execute()) {
            return answer.body().string();
        }
    }

    @Test
    public void aFileGoesByTheFamilyThatAskedForItUnlessThatOneIsGone() throws IOException {
        try (ServerSocket six = new ServerSocket(0, 9, InetAddress.getByName("::1"));
                ServerSocket four = new ServerSocket(six.getLocalPort(), 9, InetAddress.getByName("127.0.0.1"))) {
            serve(six, "6");
            serve(four, "4");
            int port = six.getLocalPort();
            String media = "r1.googlevideo.com";
            assertEquals("6", ask(media, port, "2001%3Adb8%3A%3A1", "127.0.0.1", "::1"));
            assertEquals("4", ask(media, port, "203.0.113.7", "::1", "127.0.0.1"));
            // The network lost one of them since: nobody listens there.
            assertEquals("6", ask(media, port, "203.0.113.7", "127.0.0.2", "::1"));
            assertEquals("4", ask(media, port, "2001:db8::1", "127.0.0.1"));
            // Nobody else's files are tied to an IP.
            assertEquals("6", ask("audio.spotifycdn.com", port, "203.0.113.7", "::1", "127.0.0.1"));
            assertEquals("4", ask("audio.spotifycdn.com", port, "2001:db8::1", "127.0.0.1", "::1"));
        }
    }
}
