import Foundation
@testable import Mockeca
import Testing

@MainActor
struct TrafficRowsTests {
    private func request(
        _ id: UInt64,
        _ path: String,
        method: String = "GET",
        via: UInt16 = 9090
    ) -> TrafficEvent {
        .request(
            id: id,
            method: method,
            scheme: "https",
            host: "api.example.com",
            port: nil,
            target: path,
            via: via,
            from: nil,
            at: Date(timeIntervalSinceReferenceDate: Double(id))
        )
    }

    private func done(_ id: UInt64, _ duration: UInt64, _ size: UInt64, _ type: String? = nil) -> TrafficEvent {
        .done(id: id, durationMs: duration, size: size, contentType: type)
    }

    /// With the decimal mark of the region of the Mac that runs the tests.
    private func decimal(_ value: Double) -> String {
        value.formatted(.number.precision(.fractionLength(1)))
    }

    /// Three requests: a slow mock of a payment, a fast order list and one still waiting.
    private func traffic() -> TrafficModel {
        let traffic = TrafficModel()
        traffic.apply([
            request(1, "/v1/payments", method: "POST"),
            request(2, "/v1/orders?page=2", via: 5001),
            request(3, "/v1/profile"),
            .answered(id: 1, status: 402, by: .mock(name: "Card declined")),
            done(1, 2040, 79, "application/json; charset=utf-8"),
            .response(id: 2, status: 200),
            done(2, 96, 1234, "text/html"),
        ])
        return traffic
    }

    private func paths(
        _ rows: [TrafficRow],
        _ text: String = "",
        device: String? = nil,
        sort: TrafficSort? = nil
    ) -> [String] {
        rows.shown(matching: text, device: device, sort: sort).map(\.path)
    }

    @Test func theNewestComesFirst() {
        #expect(paths(traffic().rows) == ["/v1/profile", "/v1/orders?page=2", "/v1/payments"])
    }

    @Test(arguments: [
        ("post", ["/v1/payments"]),
        ("402", ["/v1/payments"]),
        ("declined", ["/v1/payments"]),
        ("server", ["/v1/orders?page=2"]),
        ("waiting", ["/v1/profile"]),
        ("  PAGE=2 ", ["/v1/orders?page=2"]),
        ("example.com/v1/pro", ["/v1/profile"]),
        ("nothing", []),
    ])
    func theTextFiltersByMethodAddressStatusAndAnswer(text: String, found: [String]) {
        #expect(paths(traffic().rows, text) == found)
    }

    @Test func aDeviceShowsAloneAndIsNamedWhenItConnects() {
        let traffic = traffic()
        #expect(traffic.rows.map(\.deviceText) == ["This Mac", "This Mac", "This Mac"])

        traffic.name(port: 5001, "Pixel 8", ownPort: true)
        #expect(paths(traffic.rows, device: "Pixel 8") == ["/v1/orders?page=2"])

        // The port everything else shares names only what arrives from then on.
        traffic.name(port: 9090, "iOS Simulator", ownPort: false)
        traffic.apply([request(4, "/v1/cart")])
        #expect(paths(traffic.rows, device: "iOS Simulator") == ["/v1/cart"])

        traffic.forgetName(port: 9090)
        traffic.apply([request(5, "/v1/coupons")])
        #expect(traffic.rows.last?.deviceText == "This Mac")
    }

    @Test func theRequestsAndDevicesOfTheTableAreKeptCount() {
        let traffic = traffic()
        traffic.apply([.passedThrough(host: "example.com", listed: false)])
        #expect(traffic.requestCount == 3)
        #expect(traffic.devices == ["This Mac"])

        traffic.name(port: 5001, "Pixel 8", ownPort: true)
        #expect(traffic.devices == ["This Mac", "Pixel 8"])

        traffic.apply((10 ... UInt64(TrafficModel.limit + 10)).map { request($0, "/more") })
        #expect(traffic.requestCount == TrafficModel.limit)

        traffic.clear()
        #expect(traffic.requestCount == 0)
        #expect(traffic.devices.isEmpty)
    }

    @Test func rowsWithNothingInTheColumnStayLastEitherWay() {
        let rows = traffic().rows
        let ascending = TrafficSort(column: .duration, ascending: true)
        let descending = TrafficSort(column: .duration, ascending: false)

        #expect(paths(rows, sort: ascending) == ["/v1/orders?page=2", "/v1/payments", "/v1/profile"])
        #expect(paths(rows, sort: descending) == ["/v1/payments", "/v1/orders?page=2", "/v1/profile"])
    }

    @Test(arguments: [
        (TrafficColumn.time, "/v1/payments"),
        (.status, "/v1/orders?page=2"),
        (.size, "/v1/payments"),
        (.method, "/v1/profile"),
        (.path, "/v1/orders?page=2"),
        (.answeredBy, "/v1/payments"),
        (.type, "/v1/orders?page=2"),
        (.host, "/v1/profile"),
        (.device, "/v1/profile"),
    ])
    func everyColumnSorts(column: TrafficColumn, first: String) {
        // Ties stay newest first.
        let sorted = paths(traffic().rows, sort: TrafficSort(column: column, ascending: true))

        #expect(sorted.first == first)
    }

    @Test func theColumnsSayHowLongHowBigAndWhatKind() {
        let rows = traffic().rows

        #expect(rows.map(\.durationText) == ["\(decimal(2.0)) s", "96 ms", ""])
        #expect(rows.map(\.sizeText) == ["79 B", "\(decimal(1.2)) KB", ""])
        #expect(rows.map(\.typeText) == ["JSON", "HTML", ""])
        #expect(rows.map(\.statusText) == ["402", "200", "Waiting"])
        #expect(rows.map(\.answeredByText) == ["Card declined", "Server", ""])
    }

    @Test func theKindComesFromTheContentType() {
        let traffic = TrafficModel()
        let types = ["application/problem+json", "text/xml", "application/x-protobuf", "image/png", nil]
        for (index, type) in types.enumerated() {
            let id = UInt64(index + 1)
            traffic.apply([request(id, "/\(id)"), done(id, 1, 2_500_000, type)])
        }
        traffic.apply([request(9, "/none"), done(9, 1, 0)])

        #expect(traffic.rows.map(\.typeText) == ["JSON", "XML", "PROTOBUF", "PNG", "", "Empty"])
        #expect(traffic.rows.first?.sizeText == "\(decimal(2.5)) MB")
        #expect(traffic.rows.last?.sizeText == "")
    }

    @Test func theEndOfAnAnswerOfAClearedRowIsDropped() {
        let traffic = TrafficModel()
        traffic.apply([request(1, "/a")])

        traffic.clear()
        traffic.apply([done(1, 5, 5), request(2, "/b")])

        #expect(traffic.rows.map(\.duration) == [nil])
    }
}
