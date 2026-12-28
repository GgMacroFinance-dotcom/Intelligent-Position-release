# Linux、Windows 的原生部分从这里拿产品身份。环境变量 IP_PRODUCT 说编哪个产品（tool/personal.sh 会设），
# 读同一个目录里的 <产品>.env；没设就是 ToB 的 App，各处的默认值不变。
if(NOT "$ENV{IP_PRODUCT}" STREQUAL "")
  set(product_file "${CMAKE_CURRENT_LIST_DIR}/$ENV{IP_PRODUCT}.env")
  # 改了这个文件要重新生成。
  set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${product_file}")
  file(STRINGS "${product_file}" product_lines ENCODING UTF-8 REGEX "^IP_[A-Z_]+=")
  foreach(line IN LISTS product_lines)
    if(NOT line MATCHES "^(IP_[A-Z_]+)=\"([^\"\\\\]+)\"$")
      message(FATAL_ERROR "${product_file} 里这一行看不懂：${line}")
    endif()
    set(${CMAKE_MATCH_1} "${CMAKE_MATCH_2}")
  endforeach()
endif()
