require "json"
# comment
class Foo < Bar
  ATTRS = %i[a b].freeze
  def hi(name, opts = {})
    puts "hi #{name}", :sym, @ivar, nil, /re/, 42
    items.each { |x| x.to_s }
  end
end
def hi(name, count = 1)
  total = count * 2
  puts name, total, helper
end
