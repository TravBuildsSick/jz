# comment
@dataclass
class Foo(Base):
    def bar(self, x: int, y=3, *, name: str = "é") -> list[int]:
        """doc"""
        if x is not None and True:
            return [len(x), self.baz(y), f"{name!r} {x + 1}\n"]
        obj.attr = lambda a: a * 2.5
def f(a, b=1, *rest):
    total = a + b
    return [total * x for x in rest] + other + a.real
