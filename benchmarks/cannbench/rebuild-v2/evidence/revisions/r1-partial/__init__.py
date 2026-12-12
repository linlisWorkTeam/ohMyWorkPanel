"""Basic candidates; see evidence for tested and unverified scope."""
from .exp import exp
from .swi_glu import swi_glu
from .arg_max import arg_max
from .cummin import cummin
from .gather import gather
from .gcd import gcd
from .image_resize_normalize import image_resize_normalize
from .rms_norm import rms_norm
from .softmax import softmax
from .aggregate_hidden import aggregate_hidden
from .aggregate_hidden_grad import aggregate_hidden_grad
from .categorical_embedding_bag import categorical_embedding_bag
from .conv_2d import conv_2d
from .conv_3d_backprop_filter import conv_3d_backprop_filter
from .depthwise_conv_2d import depthwise_conv_2d
from .scatter_block_update import scatter_block_update
from .strided_slice import strided_slice
from .transpose import transpose

__all__ = ['exp', 'swi_glu', 'arg_max', 'cummin', 'gather', 'gcd', 'image_resize_normalize', 'rms_norm', 'softmax', 'aggregate_hidden', 'aggregate_hidden_grad', 'categorical_embedding_bag', 'conv_2d', 'conv_3d_backprop_filter', 'depthwise_conv_2d', 'scatter_block_update', 'strided_slice', 'transpose']
