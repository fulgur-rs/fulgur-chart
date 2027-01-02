require "mkmf"
require "rb_sys/mkmf"

create_rust_makefile("fulgur_chart/fulgur_chart") do |r|
  # Vega-Lite input is opt-in: pass `-- --enable-vegalite` to `gem install` or `rake`.
  r.features = ["vegalite"] if enable_config("vegalite", false)
end
