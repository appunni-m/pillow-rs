"""Pinned parity asset identities; asset bytes live only in PostgreSQL."""

from __future__ import annotations

from functools import lru_cache
import hashlib
from types import MappingProxyType
from typing import Mapping

SEED_ASSET_SHA256: Mapping[str, str] = MappingProxyType({
    'font/fonts/DejaVuSans.ttf': '4c44206cbb0238b4a07bac4c557a9254a2dc87941f6ebebfa1147c32dd73b29a',
    'font/fonts/basic-latin.ttf': 'e6bc1ae1a7f75533ef0df0b922eefff748fbdced177f4999ab55aa5031e1a585',
    'font/fonts/cff-malformed-name-index-offsets-out-of-order.otf': '7805c9993290f0bce9d0012763b2b27f02556f06b704cf7deb539ac5e429b2ab',
    'font/fonts/cff-malformed-short-header.otf': 'ed5828a8809be41e6dcdd5b8b3f4c23276fd4b4b182cd5584d39d7aa56d80ae4',
    'font/fonts/cjk-coverage.ttf': 'da97fe25bfc3db0bdf02675d16c3f23c60cac1edad480b494ba354b69f0eaaeb',
    'font/fonts/dejavu-coverage.ttf': 'c454a86ebd366167c19eb11888a49ade3eea7512849bce3b21fd4f73760d5744',
    'font/fonts/dejavu-missing-family-style.ttf': '41f9045f9cf2d72b99487a40417760c88e88849970ed3f217ae79ef4b51afacf',
    'font/fonts/embedded-strike-color-or-sbit.ttf': '4c44206cbb0238b4a07bac4c557a9254a2dc87941f6ebebfa1147c32dd73b29a',
    'font/fonts/fixed-width.ttf': '684a1fd94057ee8e97a246f4d86c3dcfc554e2f59c329a39ff2f5a1372b90fdc',
    'font/fonts/fvar-axis-size-short.ttf': '18652ff465b1ec326a361a02046ed209e3a50f70588efd94a8838f6adcb41f11',
    'font/fonts/fvar-instance-array-short.ttf': '3380d1c030f93beec3e3e9b8bd466207e9694e06edc74c6dd0dad9a2f27beffa',
    'font/fonts/hdmx_observable.ttf': '3296851697c962c9ac887e3452e844b9e042923a6511532e57ed1432c813ed8c',
    'font/fonts/head-short-eof.ttf': '5df1e876cc25704b454fb6988b4b9d8e644a94f9135f6219219d8dfdebd1d8ea',
    'font/fonts/hhea-descender-only.ttf': 'd03935ac3f404cfc16364c111224d87d19f2a0a28c3ed708cd3a82196e330811',
    'font/fonts/hhea-zero-no-os2-fallback.ttf': '7da2695b8f0f2736d079b025a1038b467a2755f9959fc7ce911d21ce52b8b2b6',
    'font/fonts/hinter-execution-too-long-loop.ttf': '0dd5c786d8443a490866bae95d532f02fa5a6a17edbef7d6c0cf8c77a3962a74',
    'font/fonts/hinter-fpgm-fdef-index-overflow.ttf': '36226920d5ed613f9a9540b3e7c1f50ae58882c840b399fa1b2ebcf0c22ffc07',
    'font/fonts/hinter-fpgm-idef-opcode-overflow.ttf': '2eab5b20faeb96dbbb5922e3fc412e74c976b7f74a9d53c452a6ad39c6391d5f',
    'font/fonts/hinter-fpgm-nested-fdef.ttf': 'f4b802694825ceaae2a2b43525554b29e7910bd079fd8aa26b82dbbfb2f0c09d',
    'font/fonts/indic-coverage.ttf': '38431987e24ee03fb9ce8a44e820429237d7ac54626d885ceb567e93e5f4c023',
    'font/fonts/invalid-maxp.ttf': 'cb350c79f2bd93c82264bac8204a19dbf18b69732ac3b84bf4d0aeced20e57de',
    'font/fonts/latin-greek-cyrillic.ttf': 'b4ff2e5f559cf9d873230633830fb1d77bcdd83e6e426f9dcf501f2360450a01',
    'font/fonts/loca-long-truncated.ttf': '2868a722bff58e37296fa895b9938337be4c6399ae11c05f7954fb1f07c89435',
    'font/fonts/maxp-v1-header-only.ttf': 'c9a29ffba75bcf4d7bcf37d3db9d133933b6ecb075beb7b71fc256ec9d57f482',
    'font/fonts/missing-hmtx.ttf': '351d095016c91f3305c41f80903ab95eaecf959a176325c8310becbcd5799456',
    'font/fonts/mvar-vertical-metrics.ttf': '50e3f01eb6f4f8315e6fb22230fe58cad91403ddd82ff320b8160da6cc5e98ef',
    'font/fonts/name-table-missing.ttf': '31eade98168af51174b2f72dafe619c8d053e872199ab6e1b8acd15c5e6dcc07',
    'font/fonts/pure-cff-cubic.otf': 'e490d31a2bc2c5574365aa345fa3b5ded57b29f7d7cc3d1dde63eedbfe2acfe6',
    'font/fonts/render-coverage.ttf': '7aed7939d6df65d284e022a139f884a266fdb94115ff79802927dfb842686e5b',
    'font/fonts/sbit-bgra-format1.ttf': '20189ba8c4c98024ff5887cba2099c7a5d8d46d7f4dd5e2d31be8815718f881d',
    'font/fonts/sbit-cblc-cbdt-gray-format1.ttf': '31300b3f41b7e9ca57ead0b3df5497bb22f267f82731f668a31841370f0f6531',
    'font/fonts/sbit-composite-bgra-success-format8.ttf': '9d31e54db7a277161312adf6f38dbbd7b8f7856626cd58eee5a1cd9f4f6a0b1c',
    'font/fonts/sbit-composite-gray2-success-format8.ttf': 'd1ba14b97fae96a4a697dd27e7c61f5d3a937ac593bb1c5c43efb3441f795ce2',
    'font/fonts/sbit-composite-gray4-success-format8.ttf': '96f8906ccc06cb7ca6884cfd370e6e4efbc48c6566d0698c1d911bcffe006905',
    'font/fonts/sbit-composite-mono-carry-success-format8.ttf': 'f09e1996edbac7d7a8f395642f177024133f623b2e6c198732675e244f545c35',
    'font/fonts/sbit-composite-negative-offset-format8.ttf': '929db80f55b00e542e49bd69eac19329417233031d42cfed1589d869d43dfc6b',
    'font/fonts/sbit-composite-negative-y-offset-format8.ttf': '3b2bff7bf15aafa73684db61bab3a0341e3e4d092bda514da29cfd235e3fedeb',
    'font/fonts/sbit-composite-out-of-bounds-format8.ttf': '37af69c48d70696344c2e59a43bc763a1a3bf193bacc1caef90a47ebce3fa954',
    'font/fonts/sbit-composite-out-of-bounds-y-format8.ttf': 'fb4cc794d507c50c5b0ba29fd332a94fe228236fad34c862bfa5265de23a0dd6',
    'font/fonts/sbit-composite-success-format8.ttf': '7f1d0297f30cbc4883b96554304e03a6f064913afab9e709ef3da2ca1ebb30d7',
    'font/fonts/sbit-composite-success-format9.ttf': 'ec49c5dfbc85f7fd3a9f2896e9e04b850d40d12d6282205620d6b813f3e374bf',
    'font/fonts/sbit-gray-format1.ttf': '59866ef21c5dd06e63acd7caecbdc9fb074cd0862408d4178c4148a737abd4d8',
    'font/fonts/sbit-gray2-format1.ttf': 'c30ebb38710eca11e27949ce5b4ae5fa8749aa7faa1bfeb9d829aebf761f1527',
    'font/fonts/sbit-gray4-format1.ttf': 'f6c196691dde436f07dac20503d5e12a76cf1d8fe5107280e0daab0d311bf0c9',
    'font/fonts/sbit-missing-small-metrics-width.ttf': 'e2b92af1586d0c852a747f445e6ea625d31d3a6326da998b8ceb231e79efe068',
    'font/fonts/sbit-mono-format1.ttf': 'eda68c0e292700ab56ab01c793bf8a272094a404d9789f85a3fc9928325d8ef0',
    'font/fonts/sbit-unsupported-bit-depth-format1.ttf': 'ae1b80693d2444164bf20eb9d08867f100a35acc15b0148488743dfb53f7dd8b',
    'font/fonts/sbit-unsupported-image-format.ttf': '6507261ab1728f0ad114edf95e395d69616abb5caef14c8eeba14856170ae854',
    'font/fonts/type1-mm-two-axis.pfb': 'e12821cbf92803ea3014e1233cdef763bf65cb50d48c5cabaac7096522691e93',
    'font/fonts/variable-name-missing-subfamily.ttf': '3aedb3aabe0469c1b3f1ff065914ef29822c980043e5560bacd86840fa6c97d4',
    'font/fonts/variable-name-platform1-fallback.ttf': '14c5a41426a033b110d5bd84b2d95972d45980a9010b81536c9952cd9f896b43',
    'font/fonts/variable-name-windows-fallback.ttf': 'e86ce4c07faa22bd2850fbbcd1ce3e1e9d23a4de5aa3f881978b55d314e65589',
    'font/fonts/variable-named-instances.ttf': 'c7ed80798946454f6cfe76e35e8fa12312eb8ee5a67b6aad5872b81ed4892054',
    'font/fonts/vertical-vhea-only.ttf': '2f2fa75c7c3b032bb5a9d697e6294d46e94f63d622d78de4f6022e346e9a041e',
    'font/pilfont/clipped_success.pil': 'e5a86f40e1f70f013432bef155f960a0afbc00f0ec4507043c60dbf78c701165',
    'font/pilfont/clipped_success.png': '47da255074ea3cf1060818d408fa6d3e4a585ad3d1e44771ab50de7e6164ff09',
    'font/pilfont/courb08.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/courb08.png': 'afdc82adb778486c71c5cc9c6f88623b3c7e5044e80ff7b32d973663eff31ed0',
    'font/pilfont/courb08_l.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/courb08_l.png': '295afa5f96b614ed0d3e13edecc6c653fa11f50d1e91fd124c3f235d64269034',
    'font/pilfont/courb08_p1.pbm': 'f73ad68e48e9ce5ecdc753165e760552d42731257ee8a4e1fab026671c06ebae',
    'font/pilfont/courb08_p1.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/courb08_p1_comments.pbm': '9d27729080cd4f66d6e37f360f7f6d88f755bcb68e614cddb9694edd2a6a55eb',
    'font/pilfont/courb08_p1_comments.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/courb08_pbm.pbm': '6cc6954ebfda623781dba1a1ba8d084df59843ee0f998cab060564549c1b535b',
    'font/pilfont/courb08_pbm.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/info_line.pil': '55c7705498d42c204bdac1f6ec22544b2f50aa90adaf916fbcb068d16f80a627',
    'font/pilfont/info_line.png': '47da255074ea3cf1060818d408fa6d3e4a585ad3d1e44771ab50de7e6164ff09',
    'font/pilfont/invalid_header.pil': '21ba5f833f2206c57f54622e7c0386b62b0078ade218b0ab4457b76f0cdbb89f',
    'font/pilfont/invalid_header.png': '47da255074ea3cf1060818d408fa6d3e4a585ad3d1e44771ab50de7e6164ff09',
    'font/pilfont/invalid_p1_raster.pbm': 'aab264e05454aaa0a713a2eca9b14fc295216114a5c856b5d733a49682f3aa58',
    'font/pilfont/invalid_p1_raster.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/invalid_p4_separator.pbm': 'dbda52e91039eaffa86ed7b26e9973e16019b8d7762abfe003674143a78cfc7b',
    'font/pilfont/invalid_p4_separator.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/invalid_pbm_width.pbm': '4bab1d6e1c318b0854911d1f0f81abe6273743d604a4e6640bb2aa9df1776ed8',
    'font/pilfont/invalid_pbm_width.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/invalid_png_glyph.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/invalid_png_glyph.png': '5464533c9647b67eb320c40ccc5959537c09102ae75388f6a7675b433e745c9d',
    'font/pilfont/invalid_source_height_rect.pil': 'aa05761c2e3fadafbae139c21b6d66275aed055b24648557d804a38585369c16',
    'font/pilfont/invalid_source_height_rect.png': '47da255074ea3cf1060818d408fa6d3e4a585ad3d1e44771ab50de7e6164ff09',
    'font/pilfont/invalid_source_rect.pil': '86d2eab97daf603d331db26253d4d0a11124e353bc76472860e482c9d10d5172',
    'font/pilfont/invalid_source_rect.png': '47da255074ea3cf1060818d408fa6d3e4a585ad3d1e44771ab50de7e6164ff09',
    'font/pilfont/mismatch_height_rect.pil': 'ec97cb4f09f7b0fe6a7de672a41e6f3cdc3dc8b3bb0ee9835eab8e78153a5d4e',
    'font/pilfont/mismatch_height_rect.png': '47da255074ea3cf1060818d408fa6d3e4a585ad3d1e44771ab50de7e6164ff09',
    'font/pilfont/mismatch_rect.pil': 'd4510f14d58c30c02aabb69e23499b357347d8201ef553bab95628bb8068da69',
    'font/pilfont/mismatch_rect.png': '47da255074ea3cf1060818d408fa6d3e4a585ad3d1e44771ab50de7e6164ff09',
    'font/pilfont/missing_glyph.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/missing_p4_raster.pbm': '0d75cd8478b905f8a711ddab8840782ff41d82bdad9c125eb030cd58097d7061',
    'font/pilfont/missing_p4_raster.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/missing_p4_raster_crlf.pbm': 'd5b5e80a6ca1bb5bd36bc6dc3f42f676674c943d167d70cc681807f4c0a59cb5',
    'font/pilfont/missing_p4_raster_crlf.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/missing_pbm_width.pbm': '27ae4c8af1987fafcc08e92284a94a65f541e2daae296ed69925d44a50fb72ed',
    'font/pilfont/missing_pbm_width.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/negative_x_clip.pil': 'e8acbb22fe53d22f032f3bf67b2db2fc281be62e11e9cb19b3873bd353d96321',
    'font/pilfont/negative_x_clip.png': '47da255074ea3cf1060818d408fa6d3e4a585ad3d1e44771ab50de7e6164ff09',
    'font/pilfont/no_newline_metrics.pil': 'f7fc2fba4a90d5001789908971e668eefde3f5bdf61f8ed439c272553ced21a6',
    'font/pilfont/no_newline_metrics.png': 'afdc82adb778486c71c5cc9c6f88623b3c7e5044e80ff7b32d973663eff31ed0',
    'font/pilfont/p4_crlf.pbm': '1da2986d1513c554bae935d555fd768043b85c7d69c176b551c94b799b09b40e',
    'font/pilfont/p4_crlf.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/positive_x_clip.pil': '7db14edc35e235a711e2c1e83b473dad35ffc714f6ed0740de75df2387bfaf9f',
    'font/pilfont/positive_x_clip.png': '47da255074ea3cf1060818d408fa6d3e4a585ad3d1e44771ab50de7e6164ff09',
    'font/pilfont/rgb_image_mode.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/rgb_image_mode.png': '9fa0f2ae2b655c877690c6ed5649dad9f248147f7e21d0f8011636c20d627162',
    'font/pilfont/truncated_metrics.pil': '6f630fcee6604c0fb9b9367d73e70216907856a5116aca7c6c2ce178d12f6339',
    'font/pilfont/truncated_metrics.png': '47da255074ea3cf1060818d408fa6d3e4a585ad3d1e44771ab50de7e6164ff09',
    'font/pilfont/truncated_p1_raster.pbm': '411928b501e7f2261280035f196cee577179822a63ade1d7872ad3ef5259c5d4',
    'font/pilfont/truncated_p1_raster.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/truncated_p4_crlf_raster.pbm': '637a84661a2f3220e4264585ce8e86d30589b7a885366912bb60b9336c1a6bfa',
    'font/pilfont/truncated_p4_crlf_raster.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/truncated_p4_raster.pbm': 'fd8f4a1a4314660b067ed7cea168be52915b1dbdaf0feb21f4edd869c9cfa170',
    'font/pilfont/truncated_p4_raster.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/unsupported_pbm_magic.pbm': '2bf4631ad9cf5004c04c085ab0e7efbf882ed452389f9e1b13967ff5dfde66e8',
    'font/pilfont/unsupported_pbm_magic.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/unterminated_pbm_comment.pbm': '731835a10faa30c76528decf1668a7ab75fcc967a88d0a59584a23dc6a44cc13',
    'font/pilfont/unterminated_pbm_comment.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'font/pilfont/zero_height.pil': '6312445164fee3aa0b08a80ab7615c798279243cdf5d1365fe980f007bcac664',
    'font/pilfont/zero_height.png': '47da255074ea3cf1060818d408fa6d3e4a585ad3d1e44771ab50de7e6164ff09',
    'font/pilfont/zero_pbm_width.pbm': '69c5d77058718c2ed5ecc88f00d00417fc1fa668ea6a97f994ace4b5b33e2832',
    'font/pilfont/zero_pbm_width.pil': '5e85438582f0e790b6b115d1afd66fa439d9fc45875af5cc760af7034d67187a',
    'image/exif-orientation6.jpg': '5d2ff2bc69a2854df3858dd8c4525776bcee4c915b37cc3af3920ff3c337058b',
    'image/l-small.png': '0cc8bf64478a5dc8ea685dc32893024213dd0eb0dc3cfddced849ba52195ab33',
    'image/p-small.gif': 'dacb11c9a76f1a096f7aa5768c1395e548b95ba11d3495c6936156d955042b72',
    'image/p-small.png': '889bd41516f7b65a0b1dee4f9d2cd85bbce602c0a2ddccf74639576e546a54d2',
    'image/p-transparency.png': '889294aa717aa8df6544604054e880483073c17d6651839d0b6a4a08ea6eb984',
    'image/rgb-small.bmp': '1be07de4fb0652b22524771ea6d9695016c472e5a627878a6786ba255f0a7d34',
    'image/rgb-small.jpg': 'c4eac9a1418c51055cec8c68c907eab4115f8b9bd6ef42e4516b7300519ecf03',
    'image/rgb-small.png': 'fccc343d9cb00e0bf3a8f2b0c07cbee37bb28ac29443925cdf56bc07890b8f76',
    'image/rgb-small.tiff': '4f0308061e693eff69533357a6126d8c8ec41d3971940d7e7be5bee0f3c54d74',
    'image/rgb-small.webp': 'a604c170ddee575e5c10228cfe64ffa01911362c598f94549dd18829d8cfa4f7',
    'image/rgba-small.png': 'f3c46bd4ab629a8049d3e1b12fa5c6369df527b0930cd34dc789e1cd7e9986d7',
    'image/rgba-small.webp': 'f690c24899c56d901b6a42572e07769eac051c9dbfa201914dd4c1ae686fddf2',
})

BUILTIN_ASSET_SHA256: Mapping[str, str] = MappingProxyType({
    'encoded-png-input': '2f1686c393cd8b93b2b3d9ca90a271a87672a28dccb22d5688cd56561d34bdc5',
    'encoded-jpeg-input': '85f310a89985c65fec1b2040bf020a6c5e2d455047f1c30bfc4f5190bfed99eb',
    'encoded-gif-input': '1691f3b382271c150e3a5fa8428e1c6d0031d614afdb81c4e56ffa3abee67564',
    'encoded-bmp-input': '59ff3f02cb0315690d634a55587649c5079111ab87432b18ec96e06d07ae8cb7',
    'encoded-tiff-input': 'fa546b3ee6ef70c3b1486118d8ecb7e9787564ea6acaf31d36349fe7f2c424ec',
    'encoded-webp-input': 'c5e8a8c2bb2f1d7b845abcbd3b215589114f636d8eaf3b4261213d8951c4fdf4',
    'encoded-ico-input': '025fc246f13759c192cbbae2a68f2b59b6478f21b31a05d77483a87e417906dd',
    'frombytes-rgb-bytearray': '8e1336ab78ebe687fd8056a37f2d3b0c32f4cf8fa8b691b653800fa693d570b9',
    'frombytes-rgb-throughput-bytearray': '2aa6fba101ff117b8c9a72e0411befa4333a0d27ae556a4db13ed1654d83c603',
})
GENERATED_BUILTIN_ASSET_NAMES = (
    'frombytes-rgb-bytearray',
    'frombytes-rgb-throughput-bytearray',
)


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def builtin_asset_sha256(name: str) -> str | None:
    if name.endswith('-input-stream'):
        name = name.removesuffix('-stream')
    return BUILTIN_ASSET_SHA256.get(name)


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def builtin_asset_digest(name: str) -> bytes | None:
    digest = builtin_asset_sha256(name)
    return None if digest is None else bytes.fromhex(digest)


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
@lru_cache(maxsize=2)
def generated_builtin_asset(name: str) -> bytes:
    if name == 'frombytes-rgb-bytearray':
        content = bytes((0x10, 0x20, 0x30))
    elif name == 'frombytes-rgb-throughput-bytearray':
        content = bytes((index * 37 + 11) & 0xff for index in range(1024 * 768 * 3))
    else:
        raise KeyError(name)
    if hashlib.sha256(content).hexdigest() != BUILTIN_ASSET_SHA256.get(name):
        raise ValueError(f'generated built-in parity asset changed: {name}')
    return content


# VERIFY: source=reviewed@2026-12-14; parity=pending; benchmark=n/a
def seed_asset_digests() -> Mapping[str, bytes]:
    return MappingProxyType({
        locator: bytes.fromhex(digest)
        for locator, digest in SEED_ASSET_SHA256.items()
    })
