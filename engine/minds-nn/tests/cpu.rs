//! Living Minds Phase 0 step 1: Burn computes on the CPU backend, natively and on Wasm.

use burn::backend::DispatchDevice;
use burn::tensor::Tensor;
use engine_minds_nn::cpu;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Small whole numbers, so the product is exact in `f32` and one expected value fits every target.
#[test]
fn a_matrix_product_on_the_cpu_gives_the_exact_numbers() {
    let device = cpu();
    let a = Tensor::<2>::from_data([[1.0, 2.0], [3.0, 4.0]], &device);
    let b = Tensor::<2>::from_data([[5.0, 6.0], [7.0, 8.0]], &device);
    let product = a.matmul(b);
    assert_eq!(product.dims(), [2, 2]);
    let values = product.into_data_as::<f32>().try_into_vec::<f32>().unwrap();
    assert_eq!(values, [19.0, 22.0, 43.0, 50.0]);
}

/// Burn's own default device follows whichever backends are compiled in, and the GPU ones come
/// first (`burn_tensor::Device`'s docs), so `cpu()` has to name Flex.
#[test]
fn the_cpu_device_is_flex_whatever_else_is_compiled_in() {
    assert!(matches!(cpu().as_dispatch(), DispatchDevice::Flex(_)));
}

#[test]
fn a_tensor_stays_on_the_device_it_was_made_on() {
    let device = cpu();
    let tensor = Tensor::<1>::from_data([1.0, 2.0, 3.0], &device);
    assert!(matches!(
        tensor.device().as_dispatch(),
        DispatchDevice::Flex(_)
    ));
}
