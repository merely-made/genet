use super::*;

fn close(actual: &Matrix3D, expected: &Matrix3D) {
    for (one, other) in actual.0.iter().zip(expected.0) {
        assert!(
            (one - other).abs() < 0.0001,
            "{actual:?} is not {expected:?}"
        );
    }
}

fn turned(axis: [f32; 3], degrees: f32) -> Matrix3D {
    let [x, y, z] = axis;
    Matrix3D::rotation(x, y, z, degrees.to_radians()).expect("rotation")
}

#[test]
fn a_flat_matrix_survives_its_parts() {
    let matrix = Matrix2D::new(1.2, 0.5, -0.25, 0.8, 12.0, -4.0);
    let again = Decomposed2D::of(matrix).expect("parts").matrix();
    close(&again.into(), &matrix.into());
}

#[test]
fn a_flat_matrix_keeps_its_skew_apart_from_its_scale() {
    let to = Matrix2D::new(7.0, 0.0, 2.0, 2.0, 6.0, 0.0);
    for (progress, expected) in [
        (-1.0, [-5.0, 0.0, 0.0, 0.0, -6.0, 0.0]),
        (0.5, [4.0, 0.0, 0.75, 1.5, 3.0, 0.0]),
        (2.0, [13.0, 0.0, 6.0, 3.0, 12.0, 0.0]),
    ] {
        let [a, b, c, d, e, f] = expected;
        let actual = Matrix2D::IDENTITY
            .interpolate(to, progress)
            .expect("middle");
        close(&actual.into(), &Matrix2D::new(a, b, c, d, e, f).into());
    }
}

#[test]
fn a_flipped_matrix_survives_its_parts() {
    for [a, b, c, d] in [
        [-1.0, 0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, -1.0],
        [0.3, 2.0, 1.0, -0.5],
        [-2.0, 0.5, 0.25, 0.75],
    ] {
        let matrix = Matrix2D::new(a, b, c, d, 3.0, 4.0);
        let again = Decomposed2D::of(matrix).expect("parts").matrix();
        close(&again.into(), &matrix.into());
    }
}

#[test]
fn flat_matrices_move_turn_and_grow_together() {
    let to = Matrix2D::new(0.0, 2.0, -2.0, 0.0, 20.0, 4.0);
    let middle = Matrix2D::IDENTITY.interpolate(to, 0.5).expect("middle");
    let root = 0.5_f32.sqrt() * 1.5;
    close(
        &middle.into(),
        &Matrix2D::new(root, root, -root, root, 10.0, 2.0).into(),
    );
}

#[test]
fn a_solid_matrix_survives_its_parts() {
    let skewed = Matrix3D::from(Matrix2D::new(1.0, 0.3, 0.4, 1.0, 5.0, 6.0));
    let matrix = Matrix3D::perspective(400.0)
        .expect("perspective")
        .multiply(&Matrix3D::translation(10.0, -20.0, 30.0))
        .multiply(&turned([1.0, 2.0, 3.0], 70.0))
        .multiply(&skewed)
        .multiply(&Matrix3D::scaling(2.0, 3.0, 0.5));
    for matrix in [
        matrix,
        matrix.multiply(&Matrix3D::scaling(1.0, -1.0, 1.0)),
        turned([1.0, -1.0, 0.0], 180.0),
        turned([0.0, 1.0, -1.0], 180.0),
        turned([1.0, 0.0, 0.0], 200.0),
    ] {
        let own = matrix.0[15];
        close(
            &Decomposed3D::of(&matrix).expect("parts").matrix(),
            &Matrix3D(matrix.0.map(|cell| cell / own)),
        );
    }
}

#[test]
fn solid_matrices_turn_along_the_shorter_arc() {
    let axis = [1.0, 2.0, 3.0];
    for (from, to, middle) in [(20.0, 80.0, 50.0), (-100.0, 100.0, 180.0)] {
        close(
            &turned(axis, from)
                .interpolate(&turned(axis, to), 0.5)
                .expect("middle"),
            &turned(axis, middle),
        );
    }
}

#[test]
fn a_matrix_without_an_inverse_has_no_middle() {
    let flat = Matrix3D::scaling(1.0, 0.0, 1.0);
    let thin = Matrix3D::scaling(1.0, 1.0, 0.0);
    for matrix in [flat, thin] {
        assert_eq!(matrix.interpolate(&Matrix3D::IDENTITY, 0.5), None);
        assert_eq!(Matrix3D::IDENTITY.interpolate(&matrix, 0.5), None);
    }
}
