#!/usr/bin/env sh
set -eu
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
src=$(mktemp)
trap 'rm -f "$src"' EXIT
cat > "$src" <<'C'
#include <vulkan/vulkan.h>
#include <vulkan/vulkan_android.h>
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
_Static_assert(sizeof(VkQueueFamilyProperties)==24 &&
    offsetof(VkQueueFamilyProperties,queueFlags)==0 &&
    offsetof(VkQueueFamilyProperties,queueCount)==4 &&
    offsetof(VkQueueFamilyProperties,timestampValidBits)==8 &&
    offsetof(VkQueueFamilyProperties,minImageTransferGranularity)==12 &&
    VK_QUEUE_GRAPHICS_BIT==1,"queue family layout and graphics flag");
_Static_assert(sizeof(VkQueryPool)==8 && VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO==11 &&
    VK_QUERY_TYPE_TIMESTAMP==2 && VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT==0x2000 &&
    VK_QUERY_RESULT_64_BIT==1 && VK_NOT_READY==1,"Vulkan timestamp query constants");
_Static_assert(VK_STRUCTURE_TYPE_MAPPED_MEMORY_RANGE==6 &&
    VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT==2 && VK_MEMORY_PROPERTY_HOST_COHERENT_BIT==4 &&
    VK_WHOLE_SIZE==UINT64_MAX,"Vulkan host invalidation constants");
struct Mapped {uint32_t stype;const void* next;VkDeviceMemory memory;uint64_t offset,size;};
SIZE(VkMappedMemoryRange,struct Mapped);
FIELD(VkMappedMemoryRange,struct Mapped,pNext,next);
FIELD(VkMappedMemoryRange,struct Mapped,memory,memory);
FIELD(VkMappedMemoryRange,struct Mapped,offset,offset);
FIELD(VkMappedMemoryRange,struct Mapped,size,size);
TYPE(vkInvalidateMappedMemoryRanges);
struct QueryPool {uint32_t stype;const void* next;uint32_t flags,kind,count,statistics;};
SIZE(VkQueryPoolCreateInfo,struct QueryPool);
FIELD(VkQueryPoolCreateInfo,struct QueryPool,pNext,next);
FIELD(VkQueryPoolCreateInfo,struct QueryPool,queryType,kind);
FIELD(VkQueryPoolCreateInfo,struct QueryPool,queryCount,count);
FIELD(VkQueryPoolCreateInfo,struct QueryPool,pipelineStatistics,statistics);
TYPE(vkCreateQueryPool);TYPE(vkDestroyQueryPool);TYPE(vkCmdResetQueryPool);TYPE(vkCmdWriteTimestamp);TYPE(vkGetQueryPoolResults);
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
_Static_assert(sizeof(VkPhysicalDeviceProperties)<=1024&&_Alignof(VkPhysicalDeviceProperties)<=8&&offsetof(VkPhysicalDeviceProperties,apiVersion)==0,"bounded API version properties storage");
_Static_assert(sizeof(VkExtensionProperties)==260&&offsetof(VkExtensionProperties,specVersion)==256,"extension ABI");
_Static_assert(VK_API_VERSION_1_1==((1<<22)|(1<<12))&&VK_FORMAT_R8G8B8A8_UNORM==37&&VK_FORMAT_A2B10G10R10_UNORM_PACK32==64&&VK_FORMAT_R16G16B16A16_SFLOAT==97&&VK_EXTERNAL_MEMORY_HANDLE_TYPE_ANDROID_HARDWARE_BUFFER_BIT_ANDROID==0x400&&VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT==4&&VK_IMAGE_USAGE_SAMPLED_BIT==4&&VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT==1&&VK_ERROR_FORMAT_NOT_SUPPORTED==-11,"AHB import constants");
_Static_assert(VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO==5&&VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO==14&&VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO==1000127001&&VK_STRUCTURE_TYPE_IMAGE_FORMAT_PROPERTIES_2==1000059003&&VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_FORMAT_INFO_2==1000059004&&VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTERNAL_IMAGE_FORMAT_INFO==1000071000&&VK_STRUCTURE_TYPE_EXTERNAL_IMAGE_FORMAT_PROPERTIES==1000071001&&VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_IMAGE_CREATE_INFO==1000072001&&VK_STRUCTURE_TYPE_ANDROID_HARDWARE_BUFFER_USAGE_ANDROID==1000129000&&VK_STRUCTURE_TYPE_ANDROID_HARDWARE_BUFFER_PROPERTIES_ANDROID==1000129001&&VK_STRUCTURE_TYPE_ANDROID_HARDWARE_BUFFER_FORMAT_PROPERTIES_ANDROID==1000129002&&VK_STRUCTURE_TYPE_IMPORT_ANDROID_HARDWARE_BUFFER_INFO_ANDROID==1000129003,"AHB sTypes");
struct ExternalInfo {uint32_t stype;const void* next;uint32_t type;};
SIZE(VkPhysicalDeviceExternalImageFormatInfo,struct ExternalInfo);FIELD(VkPhysicalDeviceExternalImageFormatInfo,struct ExternalInfo,handleType,type);
struct PhysicalFormat {uint32_t stype;const void* next;uint32_t format,kind,tiling,usage,flags;};
SIZE(VkPhysicalDeviceImageFormatInfo2,struct PhysicalFormat);FIELD(VkPhysicalDeviceImageFormatInfo2,struct PhysicalFormat,flags,flags);
struct ImageProps {VkExtent3D extent;uint32_t mips,layers,samples;uint64_t maxsize;};
SIZE(VkImageFormatProperties,struct ImageProps);FIELD(VkImageFormatProperties,struct ImageProps,maxResourceSize,maxsize);
struct ImageProps2 {uint32_t stype;void* next;struct ImageProps props;};
SIZE(VkImageFormatProperties2,struct ImageProps2);FIELD(VkImageFormatProperties2,struct ImageProps2,imageFormatProperties,props);
struct Usage {uint32_t stype;void* next;uint64_t usage;};
SIZE(VkAndroidHardwareBufferUsageANDROID,struct Usage);FIELD(VkAndroidHardwareBufferUsageANDROID,struct Usage,androidHardwareBufferUsage,usage);
struct ExtProps {uint32_t features,exported,compatible;};
SIZE(VkExternalMemoryProperties,struct ExtProps);FIELD(VkExternalMemoryProperties,struct ExtProps,compatibleHandleTypes,compatible);
struct ExtImageProps {uint32_t stype;void* next;struct ExtProps props;};
SIZE(VkExternalImageFormatProperties,struct ExtImageProps);FIELD(VkExternalImageFormatProperties,struct ExtImageProps,externalMemoryProperties,props);
struct BufferFormat {uint32_t stype;void* next;uint32_t format;uint64_t external;uint32_t flags,components[4],model,range,x,y;};
SIZE(VkAndroidHardwareBufferFormatPropertiesANDROID,struct BufferFormat);FIELD(VkAndroidHardwareBufferFormatPropertiesANDROID,struct BufferFormat,externalFormat,external);FIELD(VkAndroidHardwareBufferFormatPropertiesANDROID,struct BufferFormat,formatFeatures,flags);FIELD(VkAndroidHardwareBufferFormatPropertiesANDROID,struct BufferFormat,samplerYcbcrConversionComponents,components);FIELD(VkAndroidHardwareBufferFormatPropertiesANDROID,struct BufferFormat,suggestedYChromaOffset,y);
struct BufferProps {uint32_t stype;void* next;uint64_t size;uint32_t bits;};
SIZE(VkAndroidHardwareBufferPropertiesANDROID,struct BufferProps);FIELD(VkAndroidHardwareBufferPropertiesANDROID,struct BufferProps,allocationSize,size);FIELD(VkAndroidHardwareBufferPropertiesANDROID,struct BufferProps,memoryTypeBits,bits);
struct ImageExternal {uint32_t stype;const void* next;uint32_t types;};
SIZE(VkExternalMemoryImageCreateInfo,struct ImageExternal);FIELD(VkExternalMemoryImageCreateInfo,struct ImageExternal,handleTypes,types);
struct ImageInfo {uint32_t stype;const void* next;uint32_t flags,kind,format;VkExtent3D extent;uint32_t mips,layers,samples,tiling,usage,sharing,count;const uint32_t* queues;uint32_t layout;};
SIZE(VkImageCreateInfo,struct ImageInfo);FIELD(VkImageCreateInfo,struct ImageInfo,extent,extent);FIELD(VkImageCreateInfo,struct ImageInfo,pQueueFamilyIndices,queues);FIELD(VkImageCreateInfo,struct ImageInfo,initialLayout,layout);
struct Dedicated {uint32_t stype;const void* next;VkImage image;VkBuffer buffer;};
SIZE(VkMemoryDedicatedAllocateInfo,struct Dedicated);FIELD(VkMemoryDedicatedAllocateInfo,struct Dedicated,image,image);FIELD(VkMemoryDedicatedAllocateInfo,struct Dedicated,buffer,buffer);
struct Import {uint32_t stype;const void* next;void* buffer;};
SIZE(VkImportAndroidHardwareBufferInfoANDROID,struct Import);FIELD(VkImportAndroidHardwareBufferInfoANDROID,struct Import,buffer,buffer);
struct AllocateMem {uint32_t stype;const void* next;uint64_t size;uint32_t memory_type;};
SIZE(VkMemoryAllocateInfo,struct AllocateMem);FIELD(VkMemoryAllocateInfo,struct AllocateMem,allocationSize,size);FIELD(VkMemoryAllocateInfo,struct AllocateMem,memoryTypeIndex,memory_type);
TYPE(vkGetPhysicalDeviceProperties);TYPE(vkEnumerateDeviceExtensionProperties);TYPE(vkGetInstanceProcAddr);TYPE(vkGetDeviceProcAddr);TYPE(vkCreateImage);TYPE(vkDestroyImage);TYPE(vkAllocateMemory);TYPE(vkFreeMemory);TYPE(vkBindImageMemory);
_Static_assert(__builtin_types_compatible_p(PFN_vkGetPhysicalDeviceImageFormatProperties2,VkResult(VKAPI_PTR*)(VkPhysicalDevice,const VkPhysicalDeviceImageFormatInfo2*,VkImageFormatProperties2*)),"image format query");
_Static_assert(__builtin_types_compatible_p(PFN_vkGetAndroidHardwareBufferPropertiesANDROID,VkResult(VKAPI_PTR*)(VkDevice,const struct AHardwareBuffer*,VkAndroidHardwareBufferPropertiesANDROID*)),"hardware buffer properties query");

_Static_assert(VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO==12 && VK_STRUCTURE_TYPE_MEMORY_BARRIER==46 && VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO==5,"readback sTypes");
_Static_assert(VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT==2 && VK_MEMORY_PROPERTY_HOST_COHERENT_BIT==4 && VK_BUFFER_USAGE_TRANSFER_DST_BIT==2,"readback memory flags");
_Static_assert(VK_PIPELINE_STAGE_TRANSFER_BIT==0x1000 && VK_PIPELINE_STAGE_HOST_BIT==0x4000 && VK_ACCESS_TRANSFER_WRITE_BIT==0x1000 && VK_ACCESS_HOST_READ_BIT==0x2000,"readback barrier masks");
struct ReadbackCreate {uint32_t stype;const void* next;uint32_t flags;uint64_t size;uint32_t usage,sharing,count;const uint32_t* families;};
SIZE(VkBufferCreateInfo,struct ReadbackCreate);FIELD(VkBufferCreateInfo,struct ReadbackCreate,size,size);FIELD(VkBufferCreateInfo,struct ReadbackCreate,pQueueFamilyIndices,families);
struct ReadbackReq {uint64_t size,alignment;uint32_t types;};
SIZE(VkMemoryRequirements,struct ReadbackReq);FIELD(VkMemoryRequirements,struct ReadbackReq,memoryTypeBits,types);
struct ReadbackType {uint32_t flags,heap;};
struct ReadbackHeap {uint64_t size;uint32_t flags;};
struct ReadbackProps {uint32_t type_count;struct ReadbackType types[32];uint32_t heap_count;struct ReadbackHeap heaps[16];};
SIZE(VkPhysicalDeviceMemoryProperties,struct ReadbackProps);FIELD(VkPhysicalDeviceMemoryProperties,struct ReadbackProps,memoryTypes,types);FIELD(VkPhysicalDeviceMemoryProperties,struct ReadbackProps,memoryHeaps,heaps);
struct ReadbackBarrier {uint32_t stype;const void* next;uint32_t from,to;};
SIZE(VkMemoryBarrier,struct ReadbackBarrier);FIELD(VkMemoryBarrier,struct ReadbackBarrier,dstAccessMask,to);
TYPE(vkCreateBuffer);TYPE(vkDestroyBuffer);TYPE(vkGetBufferMemoryRequirements);TYPE(vkGetPhysicalDeviceMemoryProperties);TYPE(vkBindBufferMemory);TYPE(vkMapMemory);TYPE(vkUnmapMemory);TYPE(vkCmdFillBuffer);TYPE(vkCmdPipelineBarrier);

_Static_assert(VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER==45 && VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL==6 && VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL==7,"image copy layout");
_Static_assert(VK_IMAGE_USAGE_TRANSFER_SRC_BIT==1 && VK_IMAGE_USAGE_TRANSFER_DST_BIT==2 && VK_IMAGE_ASPECT_COLOR_BIT==1 && VK_ACCESS_TRANSFER_READ_BIT==0x800,"image copy masks");
struct CopyRange {uint32_t aspect,base_mip,levels,base_layer,layers;};
SIZE(VkImageSubresourceRange,struct CopyRange);FIELD(VkImageSubresourceRange,struct CopyRange,layerCount,layers);
struct CopyBarrier {uint32_t stype; const void* next;uint32_t from_access,to_access,old,new,from_family,to_family;VkImage image;struct CopyRange range;};
SIZE(VkImageMemoryBarrier,struct CopyBarrier);FIELD(VkImageMemoryBarrier,struct CopyBarrier,image,image);FIELD(VkImageMemoryBarrier,struct CopyBarrier,subresourceRange,range);
struct CopyLayers {uint32_t aspect,mip,base_layer,layers;};
struct ReadbackImageCopy {uint64_t offset;uint32_t row_length,image_height;struct CopyLayers layers;int32_t image_offset[3];VkExtent3D extent;};
SIZE(VkBufferImageCopy,struct ReadbackImageCopy);FIELD(VkBufferImageCopy,struct ReadbackImageCopy,imageSubresource,layers);FIELD(VkBufferImageCopy,struct ReadbackImageCopy,imageExtent,extent);
_Static_assert(sizeof(VkClearColorValue)==sizeof(float[4]) && _Alignof(VkClearColorValue)==_Alignof(float[4]),"clear color pointer ABI");
TYPE(vkGetImageMemoryRequirements);TYPE(vkCmdClearColorImage);TYPE(vkCmdCopyImageToBuffer);

_Static_assert(VK_QUEUE_FAMILY_FOREIGN_EXT == (~2U) && VK_IMAGE_LAYOUT_GENERAL == 1 &&
 VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT == 1 && VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT == 0x2000 &&
 VK_PIPELINE_STAGE_ALL_COMMANDS_BIT == 0x10000 && VK_ACCESS_MEMORY_WRITE_BIT == 0x10000,
 "foreign ownership handoff constants");

C
for triple in aarch64-linux-android26 armv7a-linux-androideabi26 i686-linux-android26 x86_64-linux-android26; do
 "$bin/$triple-clang" -x c -std=c11 -fsyntax-only "$src"
 printf 'Vulkan queue ABI matched: %s\n' "$triple"
done
