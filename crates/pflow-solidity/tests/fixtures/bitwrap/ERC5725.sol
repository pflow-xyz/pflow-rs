// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

/// @title ERC5725
/// @notice Generated from arcnet schema (version ERC-05725:1.0.0)
/// @dev This contract was auto-generated from a Petri net model
/// @dev IMPORTANT: This contract includes basic access control. Review and enhance for production use.

contract ERC5725 {
    struct VestingSchedule {
        uint256 start;
        uint256 cliff;
        uint256 end;
        uint256 total;
        bool revocable;
        uint256 revokedAt;
    }

    // ============ Access Control ============
    // Basic ownership model. For production, consider OpenZeppelin's Ownable or AccessControl.

    address public contractOwner;

    error Unauthorized();
    error ZeroAddress();

    modifier onlyOwner() {
        if (msg.sender != contractOwner) revert Unauthorized();
        _;
    }

    event OwnershipTransferred(address indexed previousOwner, address indexed newOwner);

    // ============ State Variables ============

    uint256 public currentEpoch;
    uint256 internal eventSequence;
    address internal payoutToken;
    mapping(uint256 => VestingSchedule) internal schedules;
    mapping(uint256 => address) internal owners;
    mapping(uint256 => uint256) internal claimed;
    mapping(uint256 => address) internal creators;
    uint256 internal totalLocked;
    uint256 internal nextTokenId = 1;

    // ============ Events ============

    event Create(uint256 epoch, uint256 seq, address indexed caller, address beneficiary, uint256 tokenId, uint256 total);
    event Claim(uint256 epoch, uint256 seq, uint256 tokenId, uint256 claimAmount);
    event Transfer(uint256 epoch, uint256 seq, address indexed to, uint256 tokenId);
    event Revoke(uint256 epoch, uint256 seq, uint256 tokenId, uint256 unvestedAmount);
    event Burn(uint256 epoch, uint256 seq, uint256 tokenId);

    // ============ Constructor ============

    constructor() {
        contractOwner = msg.sender;
        emit OwnershipTransferred(address(0), msg.sender);
    }

    // ============ create ============

    function create(address beneficiary, uint256 tokenId, uint256 total, uint256 start, uint256 cliff, uint256 end, bool revocable, uint256 schedule) external {
        require(total > 0, "total > 0");
        require(end > start, "end > start");
        require(beneficiary != address(0), "zero address");

        nextTokenId -= 1;
        schedules[tokenId] = VestingSchedule(start, cliff, end, total, revocable, 0);
        owners[tokenId] = beneficiary;
        creators[tokenId] = msg.sender;
        totalLocked += total;
        nextTokenId += 1;

        emit Create(currentEpoch, eventSequence++, msg.sender, beneficiary, tokenId, total);
    }

    // ============ claim ============

    function claim(uint256 tokenId, uint256 claimAmount) external {
        require(vestedAmount(tokenId) > claimed[tokenId], "vestedAmount(tokenId) > claimed[tokenId]");

        delete schedules[tokenId];
        totalLocked -= claimAmount;
        claimed[tokenId] += claimAmount;

        emit Claim(currentEpoch, eventSequence++, tokenId, claimAmount);
    }

    // ============ transfer ============

    function transfer(address from, address to, uint256 tokenId) external {
        require(owners[tokenId] == from, "owners[tokenId] == from");
        require(to != address(0), "zero address");

        owners[tokenId] = to;

        emit Transfer(currentEpoch, eventSequence++, to, tokenId);
    }

    // ============ revoke ============

    function revoke(uint256 tokenId, uint256 unvestedAmount, uint256 total, uint256 start, uint256 cliff, uint256 end, bool revocable, uint256 schedule) external {
        require(creators[tokenId] == msg.sender, "creators[tokenId] == msg.sender");
        require(schedules[tokenId].revocable, "precondition failed");
        require(schedules[tokenId].revokedAt == 0, "schedules[tokenId].revokedAt == 0");

        totalLocked -= unvestedAmount;
        schedules[tokenId] = VestingSchedule(start, cliff, end, total, revocable, 0);

        emit Revoke(currentEpoch, eventSequence++, tokenId, unvestedAmount);
    }

    // ============ burn ============

    function burn(uint256 tokenId, uint256 amount) external {
        require(owners[tokenId] == msg.sender, "owners[tokenId] == msg.sender");
        require(claimed[tokenId] >= schedules[tokenId].total, "precondition failed");

        delete schedules[tokenId];
        claimed[tokenId] -= amount;

        emit Burn(currentEpoch, eventSequence++, tokenId);
    }

    // ============ Epoch Functions ============

    /// @notice Advance the epoch counter (admin only)
    function advanceEpoch(uint256 epochs) external onlyOwner {
        currentEpoch += epochs;
        eventSequence = 0;
    }

    function vestedAmount(uint256 tokenId) public view returns (uint256) {
        VestingSchedule storage s = schedules[tokenId];
        if (currentEpoch < s.cliff) {
            return 0;
        }
        if (currentEpoch >= s.end) {
            return s.total;
        }
        // Linear vesting between cliff and end
        uint256 elapsed = currentEpoch - s.start;
        uint256 duration = s.end - s.start;
        return (s.total * elapsed) / duration;
    }

    function claimableAmount(uint256 tokenId) public view returns (uint256) {
        uint256 vested = vestedAmount(tokenId);
        uint256 alreadyClaimed = claimed[tokenId];
        if (vested <= alreadyClaimed) {
            return 0;
        }
        return vested - alreadyClaimed;
    }

    // ============ View Functions ============

    // ============ Admin Functions ============

    /// @notice Transfer ownership to a new address
    /// @param newOwner The address to transfer ownership to
    function transferOwnership(address newOwner) external onlyOwner {
        if (newOwner == address(0)) revert ZeroAddress();
        emit OwnershipTransferred(contractOwner, newOwner);
        contractOwner = newOwner;
    }

    /// @notice Renounce ownership (BE CAREFUL - this is irreversible)
    function renounceOwnership() external onlyOwner {
        emit OwnershipTransferred(contractOwner, address(0));
        contractOwner = address(0);
    }

    // ============ Testing Helpers ============
    // WARNING: Remove these before deploying to mainnet.

    address internal originalOwner;
    address internal previousOwner;

    /// @notice Allows any caller to become the contract owner (TESTING ONLY)
    function unsafeBecomeOwner() external {
        if (originalOwner == address(0)) {
            originalOwner = contractOwner;
        }
        previousOwner = contractOwner;
        emit OwnershipTransferred(contractOwner, msg.sender);
        contractOwner = msg.sender;
    }

    function unsafeRestoreOwner() external {
        emit OwnershipTransferred(contractOwner, previousOwner);
        contractOwner = previousOwner;
    }

    function unsafeRestoreOriginalOwner() external {
        emit OwnershipTransferred(contractOwner, originalOwner);
        contractOwner = originalOwner;
    }

}
