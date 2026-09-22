#include <vector>
namespace ns { template <typename T> class V : public std::vector<T> { void f() const { this->push_back(nullptr); auto s = R"(raw)"; } }; }
