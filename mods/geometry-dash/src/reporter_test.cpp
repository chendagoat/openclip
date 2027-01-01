// Sends a few reports the way the mod does, to whatever the file names:
//
//   reporter_test <address file>
#include "reporter.hpp"

int main(int count, char** arguments) {
    if (count != 2) return 1;
    Reporter reporter(arguments[1], std::chrono::milliseconds(300));
    std::this_thread::sleep_for(std::chrono::milliseconds(700));
    reporter.report("best", "Back \"On\" Track\\\n\xe9", 64);
    reporter.report("complete", "Stereo Madness", 100);
    std::this_thread::sleep_for(std::chrono::milliseconds(500));
}
