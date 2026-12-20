#include <string>
extern "C" unsigned long long probe(unsigned long long);
thread_local unsigned long long value = 40;
int main(int argc, char **argv) {
    std::string s = argc ? argv[0] : "silica";
    return s.empty() || probe(value) != 41;
}
