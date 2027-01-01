// Sends short reports to openclip on the same computer. Knows nothing of the game or of Geode, so it
// can be tried without them: see reporter_test.cpp.
#pragma once

#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <deque>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <string>
#include <string_view>
#include <thread>
#include <utility>

#ifdef _WIN32
// Geode brings Windows' older header, which has all that's needed here and can't be mixed with the
// newer one.
#ifndef _WINSOCKAPI_
#include <winsock2.h>
#endif
#pragma comment(lib, "ws2_32.lib")
#else
#include <arpa/inet.h>
#include <csignal>
#include <netinet/in.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>
#endif

class Reporter {
public:
    // openclip writes its address into this file: a port and a secret.
    explicit Reporter(
        std::filesystem::path address, std::chrono::milliseconds every = std::chrono::seconds(10)
    ) : m_address(std::move(address)), m_every(every) {
        std::thread([this] { this->work(); }).detach();
    }
    Reporter(Reporter const&) = delete;
    Reporter& operator=(Reporter const&) = delete;

    // Returns at once. The game must never wait for openclip.
    void report(std::string_view event, std::string_view level, int percent) {
        auto text = ",\"event\":\"" + std::string(event) + "\",\"level\":\"" + escaped(level) +
            "\",\"percent\":" + std::to_string(percent < 0 ? 0 : percent) + "}";
        {
            std::lock_guard lock(m_mutex);
            if (m_waiting.size() >= 16) return;
            m_waiting.push_back(std::move(text));
        }
        m_wake.notify_one();
    }

private:
    std::filesystem::path m_address;
    std::chrono::milliseconds m_every;
    std::mutex m_mutex;
    std::condition_variable m_wake;
    std::deque<std::string> m_waiting;

    // Sends what there is, and says that the game is open when there has been nothing for a while.
    void work() {
#ifdef _WIN32
        WSADATA data;
        if (WSAStartup(MAKEWORD(2, 2), &data) != 0) return;
#endif
        std::string next = ",\"event\":\"open\"}";
        while (true) {
            this->send(next);
            std::unique_lock lock(m_mutex);
            if (m_wake.wait_for(lock, m_every, [this] { return !m_waiting.empty(); })) {
                next = std::move(m_waiting.front());
                m_waiting.pop_front();
            } else {
                next = ",\"event\":\"open\"}";
            }
        }
    }

    // What can't be sent is dropped: openclip isn't open, or doesn't want to know.
    void send(std::string const& rest) {
        int port = 0;
        std::string secret;
        // Read every time, because openclip can be turned on while the game is open.
        std::ifstream file(m_address);
        if (!(file >> port >> secret) || port <= 0 || port > 65535) return;
        auto body = "{\"token\":\"" + escaped(secret) + "\"" + rest;
        auto request = "POST /geometry-dash HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n"
                       "Content-Type: application/json\r\nContent-Length: " +
            std::to_string(body.size()) + "\r\n\r\n" + body;

        auto socket = ::socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
#ifdef _WIN32
        if (socket == INVALID_SOCKET) return;
        DWORD wait = 2000;
        auto const close = [socket] { closesocket(socket); };
        int const flags = 0;
#else
        if (socket < 0) return;
        timeval wait{2, 0};
        auto const close = [socket] { ::close(socket); };
#ifdef MSG_NOSIGNAL
        int const flags = MSG_NOSIGNAL;
#else
        int const flags = 0;
        int yes = 1;
        setsockopt(socket, SOL_SOCKET, SO_NOSIGPIPE, &yes, sizeof(yes));
#endif
#endif
        setsockopt(socket, SOL_SOCKET, SO_SNDTIMEO, reinterpret_cast<char const*>(&wait), sizeof(wait));
        setsockopt(socket, SOL_SOCKET, SO_RCVTIMEO, reinterpret_cast<char const*>(&wait), sizeof(wait));
        sockaddr_in to{};
        to.sin_family = AF_INET;
        to.sin_port = htons(static_cast<unsigned short>(port));
        to.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        if (::connect(socket, reinterpret_cast<sockaddr*>(&to), sizeof(to)) == 0) {
            size_t sent = 0;
            while (sent < request.size()) {
                auto const count =
                    ::send(socket, request.data() + sent, static_cast<int>(request.size() - sent), flags);
                if (count <= 0) break;
                sent += static_cast<size_t>(count);
            }
            // Waits for the answer, so reports arrive in order.
            char answer[256];
            while (::recv(socket, answer, sizeof(answer), 0) > 0) {
            }
        }
        close();
    }

    static std::string escaped(std::string_view text) {
        std::string out;
        for (unsigned char c : text) {
            if (c == '"' || c == '\\') {
                out += '\\';
                out += static_cast<char>(c);
            } else if (c < 0x20 || c >= 0x7f) {
                // The game has no other letters, and half of one would spoil the whole report.
                char code[8];
                std::snprintf(code, sizeof(code), "\\u%04x", c);
                out += code;
            } else {
                out += static_cast<char>(c);
            }
        }
        return out;
    }
};
