#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <vulkan/vulkan.h>
#include <stddef.h>
#define TYPE(fn) _Static_assert(__builtin_types_compatible_p(__typeof__(&fn),PFN_##fn),#fn " prototype")
#define SIZE(T,M) _Static_assert(sizeof(T)==sizeof(M) && _Alignof(T)==_Alignof(M),#T " mirror size/align")
#define FIELD(T,M,A,B) _Static_assert(offsetof(T,A)==offsetof(M,B),#T "." #A)
_Static_assert(sizeof(VkFence)==8 && sizeof(VkCommandPool)==8 && sizeof(VkInstance)==sizeof(void*) && sizeof(VkPhysicalDevice)==sizeof(void*) && sizeof(VkDevice)==sizeof(void*) && sizeof(VkCommandBuffer)==sizeof(void*) && sizeof(VkQueue)==sizeof(void*),"Vulkan handle ABI");
_Static_assert(sizeof(VkStructureType)==4&&sizeof(VkResult)==4&&sizeof(VkFlags)==4,"Vulkan integer ABI");
_Static_assert(VK_STRUCTURE_TYPE_APPLICATION_INFO==0&&VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO==1&&VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO==2&&VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO==3&&VK_STRUCTURE_TYPE_SUBMIT_INFO==4&&VK_STRUCTURE_TYPE_FENCE_CREATE_INFO==8&&VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO==39&&VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO==40&&VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO==42,"Vulkan sType");
_Static_assert(VK_SUCCESS==0&&VK_TIMEOUT==2&&VK_INCOMPLETE==5&&VK_ERROR_DEVICE_LOST==-4&&VK_ERROR_INCOMPATIBLE_DRIVER==-9&&VK_QUEUE_GRAPHICS_BIT==1&&VK_COMMAND_POOL_CREATE_TRANSIENT_BIT==1&&VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT==1&&VK_COMMAND_BUFFER_LEVEL_PRIMARY==0&&VK_API_VERSION_1_0==(1<<22),"Vulkan constants");
struct App { uint32_t stype; const void* next; const char* app; uint32_t av; const char* engine; uint32_t ev,api; };
SIZE(VkApplicationInfo,struct App); FIELD(VkApplicationInfo,struct App,pNext,next); FIELD(VkApplicationInfo,struct App,pApplicationName,app); FIELD(VkApplicationInfo,struct App,applicationVersion,av); FIELD(VkApplicationInfo,struct App,pEngineName,engine); FIELD(VkApplicationInfo,struct App,engineVersion,ev); FIELD(VkApplicationInfo,struct App,apiVersion,api);
struct Instance { uint32_t stype;const void* next;uint32_t flags;const struct App* appinfo;uint32_t layers;const char* const* ln;uint32_t ext;const char* const* en; };
SIZE(VkInstanceCreateInfo,struct Instance);FIELD(VkInstanceCreateInfo,struct Instance,pApplicationInfo,appinfo);FIELD(VkInstanceCreateInfo,struct Instance,enabledLayerCount,layers);FIELD(VkInstanceCreateInfo,struct Instance,ppEnabledLayerNames,ln);FIELD(VkInstanceCreateInfo,struct Instance,enabledExtensionCount,ext);FIELD(VkInstanceCreateInfo,struct Instance,ppEnabledExtensionNames,en);
_Static_assert(sizeof(VkQueueFamilyProperties)==24&&offsetof(VkQueueFamilyProperties,minImageTransferGranularity)==12,"queue family layout");
struct DeviceQueue {uint32_t stype;const void* next;uint32_t flags,family,count;const float* priority;};
SIZE(VkDeviceQueueCreateInfo,struct DeviceQueue);FIELD(VkDeviceQueueCreateInfo,struct DeviceQueue,queueFamilyIndex,family);FIELD(VkDeviceQueueCreateInfo,struct DeviceQueue,queueCount,count);FIELD(VkDeviceQueueCreateInfo,struct DeviceQueue,pQueuePriorities,priority);
struct Device {uint32_t stype;const void* next;uint32_t flags,count;const struct DeviceQueue* queues;uint32_t layers;const char*const* ln;uint32_t ext;const char*const* en;const void* features;};
SIZE(VkDeviceCreateInfo,struct Device);FIELD(VkDeviceCreateInfo,struct Device,pQueueCreateInfos,queues);FIELD(VkDeviceCreateInfo,struct Device,enabledLayerCount,layers);FIELD(VkDeviceCreateInfo,struct Device,ppEnabledLayerNames,ln);FIELD(VkDeviceCreateInfo,struct Device,enabledExtensionCount,ext);FIELD(VkDeviceCreateInfo,struct Device,ppEnabledExtensionNames,en);FIELD(VkDeviceCreateInfo,struct Device,pEnabledFeatures,features);
struct Pool {uint32_t stype;const void* next;uint32_t flags,family;};
SIZE(VkCommandPoolCreateInfo,struct Pool);FIELD(VkCommandPoolCreateInfo,struct Pool,queueFamilyIndex,family);
struct Allocate {uint32_t stype;const void*next;VkCommandPool pool;uint32_t level,count;};
SIZE(VkCommandBufferAllocateInfo,struct Allocate);FIELD(VkCommandBufferAllocateInfo,struct Allocate,commandPool,pool);FIELD(VkCommandBufferAllocateInfo,struct Allocate,level,level);FIELD(VkCommandBufferAllocateInfo,struct Allocate,commandBufferCount,count);
struct Begin {uint32_t stype;const void*next;uint32_t flags;const void*inheritance;};
SIZE(VkCommandBufferBeginInfo,struct Begin);FIELD(VkCommandBufferBeginInfo,struct Begin,pInheritanceInfo,inheritance);
struct Fence {uint32_t stype;const void*next;uint32_t flags;};
SIZE(VkFenceCreateInfo,struct Fence);
struct Submit {uint32_t stype;const void* next;uint32_t wc;const VkSemaphore* ws;const uint32_t* stages;uint32_t cc;const VkCommandBuffer* cmds;uint32_t sc;const VkSemaphore* ss;};
SIZE(VkSubmitInfo,struct Submit);FIELD(VkSubmitInfo,struct Submit,pWaitSemaphores,ws);FIELD(VkSubmitInfo,struct Submit,pWaitDstStageMask,stages);FIELD(VkSubmitInfo,struct Submit,commandBufferCount,cc);FIELD(VkSubmitInfo,struct Submit,pCommandBuffers,cmds);FIELD(VkSubmitInfo,struct Submit,signalSemaphoreCount,sc);FIELD(VkSubmitInfo,struct Submit,pSignalSemaphores,ss);
TYPE(vkCreateInstance);TYPE(vkDestroyInstance);TYPE(vkEnumeratePhysicalDevices);TYPE(vkGetPhysicalDeviceQueueFamilyProperties);TYPE(vkCreateDevice);TYPE(vkDestroyDevice);TYPE(vkGetDeviceQueue);TYPE(vkCreateCommandPool);TYPE(vkDestroyCommandPool);TYPE(vkResetCommandPool);TYPE(vkAllocateCommandBuffers);TYPE(vkBeginCommandBuffer);TYPE(vkEndCommandBuffer);TYPE(vkCreateFence);TYPE(vkDestroyFence);TYPE(vkResetFences);TYPE(vkQueueSubmit);TYPE(vkWaitForFences);TYPE(vkDeviceWaitIdle);
C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'Vulkan queue ABI matched: %s\n' "$triple"
done
