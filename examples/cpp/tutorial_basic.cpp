// Keeps a result in a smart pointer, and asks which versions of OpenMP have
// the directive.
#include "roup.h"

#include <algorithm>
#include <cstdlib>
#include <iostream>
#include <memory>
#include <string_view>

struct Free {
    void operator()(const RoupParseResult *result) const { roup_free(result); }
};
using Result = std::unique_ptr<const RoupParseResult, Free>;

static std::string_view text(const RoupString &string) {
    return {string.data, string.length};
}

int main() {
    constexpr std::string_view source = "#pragma omp master";
    const Result result(roup_parse_openmp(source.data(), source.size(),
                                          ROUP_HOST_STANDARD_CPP23,
                                          ROUP_SOURCE_FORM_PRAGMA, nullptr));
    if (result->error) {
        std::cerr << text(result->error->message) << '\n';
        return EXIT_FAILURE;
    }

    const RoupOpenMpVersionList &versions = result->openmp->compatible_versions;
    const auto end = versions.items + versions.count;
    if (std::find(versions.items, end, ROUP_OPEN_MP_VERSION_V6_0) == end) {
        std::cerr << "OpenMP 6.0 accepts older directives, too\n";
        return EXIT_FAILURE;
    }
    std::cout << "the directive fits " << versions.count << " versions\n";
    return EXIT_SUCCESS;
}
